//! Wave 73 anti-poisoning split-DNS cache & MagicDNS diagnostic control-plane RPC handlers:
//! `dns.cache_stats`, `dns.flush_cache`, and `dns.explain_split`.
//!
//! 100% reuses `flx_core::dns::{UnifiedDnsEngine, DnsHealthWatchdog, normalize_dns_host}` and
//! `flx_mesh::CircleManager` hard circle isolation for `.flx` MagicDNS.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{Actor, GuardrailError, JsonObj, PlaneContext, jval, normalize_dns_host};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{MAGIC_DNS_TLD, PERSONAL_CIRCLE_ID};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::handlers_wave73_dns_eval::{
    classify_split_route, parse_answer_ips, sanitize_answer_ips,
};
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;
use crate::sync_pipe::validate_circle_id;
use crate::tunnel::guard::contains_control_or_invisible;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const FLUSH_KEYS: &[&str] = &["domain", "circle_id"];
const EXPLAIN_KEYS: &[&str] = &["domain", "circle_id", "answer_ips"];

/// Dispatch Wave 73 `dns.cache_stats` / `dns.flush_cache` / `dns.explain_split` RPC methods.
pub(crate) fn try_route_wave73_dns_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "dns.cache_stats" => Some(Box::pin(handle_dns_cache_stats(rt, cat, loc, p))),
        "dns.flush_cache" => Some(Box::pin(handle_dns_flush_cache(rt, cat, loc, p))),
        "dns.explain_split" => Some(Box::pin(handle_dns_explain_split(rt, cat, loc, p))),
        _ => crate::handlers_wave66_sovereign::try_route_wave66_sovereign_rpc(
            rt, cat, loc, method, p,
        ),
    }
}

async fn guard_dns_trusted(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
) -> Result<(Actor, PlaneContext), Box<ResponseEnvelope>> {
    if let Err(err) = validate_actor_kind(p) {
        return Err(Box::new(err_env(cat, loc, step, err)));
    }
    let deny = "untrusted_external cannot access split-DNS control plane";
    parse_trusted_ctx(rt, cat, loc, p, (step, step), deny)
        .await
        .map_err(Box::new)
}

fn validate_strict_domain(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "domain",
            "domain contains forbidden control or invisible characters",
        ));
    }
    normalize_dns_host(raw.trim())
}

async fn handle_dns_cache_stats(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "dns.cache_stats";
    if let Err(env) = guard_dns_trusted(rt, cat, loc, step, p).await {
        return *env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, step, err);
    }

    let _ = rt.dns.purge_expired_cache();
    let stats = rt.dns.stats();
    let wd = rt.dns.watchdog_snapshot();
    let poison_blocked = stats
        .poison_blocked
        .saturating_add(wd.total_poisoned_detected)
        .saturating_add(wd.total_fake_ip_loopbacks);

    let (magic_dns_circles, magic_dns_suffixes) = {
        let circles = rt.wave31.circles.read().await;
        let mut names = Vec::new();
        let mut suffixes = BTreeMap::new();
        for view in circles.list_circles() {
            if view.enabled {
                names.push(view.circle_id.clone());
                suffixes.insert(view.circle_id, view.dns_suffix);
            }
        }
        names.sort();
        (names, suffixes)
    };

    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "entries": stats.cache_entries,
            "max_entries": stats.cache_capacity,
            "hits": stats.cache_hits,
            "misses": stats.cache_misses,
            "flushes": stats.cache_flushes,
            "poison_blocked": poison_blocked,
            "expired_evicted": stats.cache_expired_evicted,
            "magic_dns_circles": jval(&magic_dns_circles),
            "magic_dns_suffixes": jval(&magic_dns_suffixes),
            "fake_ip_entries": stats.fake_ip_entries,
            "fake_ip_capacity": stats.fake_ip_capacity,
        }),
    )
}

async fn handle_dns_flush_cache(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "dns.flush_cache";
    let (actor, ctx) = match guard_dns_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let (domain, circle_id) = match parse_flush_params(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let circle_suffix = if let Some(ref cid) = circle_id {
        let circles = rt.wave31.circles.read().await;
        let Some(view) = circles.get_circle(cid) else {
            return err_env(cat, loc, step, GuardrailError::not_found(cid));
        };
        Some(view.dns_suffix)
    } else {
        None
    };

    if let (Some(dom), Some(sfx)) = (domain.as_deref(), circle_suffix.as_deref()) {
        let dot_tld = format!(".{MAGIC_DNS_TLD}");
        let dot_sfx = format!(".{sfx}");
        if (dom == MAGIC_DNS_TLD || dom.ends_with(&dot_tld))
            && dom != sfx
            && !dom.ends_with(&dot_sfx)
        {
            return err_env(
                cat,
                loc,
                step,
                GuardrailError::unauthorized(step, "cross-circle .flx cache flush denied"),
            );
        }
    }

    let (scope, flushed_count) = match (domain.as_deref(), circle_suffix.as_deref()) {
        (Some(dom), _) => match rt.dns.flush_cache_domain(dom) {
            Ok(n) => ("domain", n),
            Err(err) => return err_env(cat, loc, step, err),
        },
        (None, Some(sfx)) => ("circle", rt.dns.flush_cache_suffix(sfx)),
        (None, None) => ("all", rt.dns.flush_cache()),
    };
    let remaining_entries = rt.dns.stats().cache_entries;
    let detail = format!(
        "scope={scope},domain={},circle={},flushed={flushed_count}",
        domain.as_deref().unwrap_or("*"),
        circle_id.as_deref().unwrap_or("*")
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "dns_flush_cache", step, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "scope": scope,
                "domain": domain,
                "circle_id": circle_id,
                "flushed_count": flushed_count,
                "remaining_entries": remaining_entries,
            }),
        ),
        Err(err) => err_env(cat, loc, step, err),
    }
}

fn parse_flush_params(p: &Value) -> Result<(Option<String>, Option<String>), GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(FLUSH_KEYS, RPC_META_KEYS)?;
    let dom = obj
        .opt_str("domain")?
        .map(|raw| validate_strict_domain(&raw))
        .transpose()?;
    let cid = obj
        .opt_str("circle_id")?
        .map(|raw| validate_circle_id(&raw))
        .transpose()?;
    Ok((dom, cid))
}

async fn handle_dns_explain_split(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "dns.explain_split";
    if let Err(env) = guard_dns_trusted(rt, cat, loc, step, p).await {
        return *env;
    }
    let (canonical, req_circle, answer_ips) = match (|| -> Result<_, GuardrailError> {
        let obj = JsonObj::from_value(p, false)?;
        obj.deny_unknown(EXPLAIN_KEYS, RPC_META_KEYS)?;
        let dom = validate_strict_domain(&obj.req_str("domain")?)?;
        let cid = obj
            .opt_str("circle_id")?
            .map(|raw| validate_circle_id(&raw))
            .transpose()?;
        Ok((dom, cid, parse_answer_ips(p)?))
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let effective_circle = req_circle.as_deref().unwrap_or(PERSONAL_CIRCLE_ID);
    let decision = classify_split_route(rt, &canonical, effective_circle).await;
    let (blocked_ips, sanitized_ips) = sanitize_answer_ips(rt, decision.route, answer_ips);
    let poisoned = !blocked_ips.is_empty();

    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "domain": canonical,
            "route": decision.route,
            "reason": decision.reason,
            "circle_id": effective_circle,
            "target_circle_id": decision.target_circle_id,
            "magic_dns_allowed": decision.magic_dns_allowed,
            "resolved_ip": decision.resolved_ip,
            "matched_service_pack": decision.matched_service_pack,
            "upstreams": jval(&decision.upstreams),
            "poisoned": poisoned,
            "blocked_ips": jval(&blocked_ips),
            "sanitized_ips": jval(&sanitized_ips),
            "poison_blocked_delta": blocked_ips.len(),
        }),
    )
}
