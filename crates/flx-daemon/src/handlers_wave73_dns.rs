//! Wave 73 anti-poisoning split-DNS cache & MagicDNS diagnostic control-plane RPC handlers:
//! `dns.cache_stats`, `dns.flush_cache`, and `dns.explain_split` unified into one compact
//! async state machine.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj, normalize_dns_host};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{MAGIC_DNS_TLD, PERSONAL_CIRCLE_ID};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave73_dns_eval::{
    classify_split_route, parse_answer_ips, sanitize_answer_ips,
};
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::validate_circle_id;
use crate::tunnel::guard::contains_control_or_invisible;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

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
        "dns.cache_stats" => Some(Box::pin(handle_dns_rpc(rt, cat, loc, 0, p))),
        "dns.flush_cache" => Some(Box::pin(handle_dns_rpc(rt, cat, loc, 1, p))),
        "dns.explain_split" => Some(Box::pin(handle_dns_rpc(rt, cat, loc, 2, p))),
        _ => crate::handlers_wave66_sovereign::try_route_wave66_sovereign_rpc(
            rt, cat, loc, method, p,
        ),
    }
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

#[inline(never)]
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

#[inline(never)]
fn parse_explain_params(
    p: &Value,
) -> Result<(String, Option<String>, Vec<std::net::IpAddr>), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(EXPLAIN_KEYS, RPC_META_KEYS)?;
    let dom = validate_strict_domain(&obj.req_str("domain")?)?;
    let cid = obj
        .opt_str("circle_id")?
        .map(|raw| validate_circle_id(&raw))
        .transpose()?;
    Ok((dom, cid, parse_answer_ips(p)?))
}

async fn handle_dns_rpc(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "dns.cache_stats",
        1 => "dns.flush_cache",
        _ => "dns.explain_split",
    };
    let (actor, ctx) = match rt
        .guard_trusted(
            cat,
            loc,
            step,
            p,
            "untrusted_external cannot access split-DNS control plane",
        )
        .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };

    match op {
        0 => {
            if let Err(err) =
                JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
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
                let mut suffixes = flx_core::VecMap::new();
                for view in circles.list_circles() {
                    if view.enabled {
                        names.push(view.circle_id.clone());
                        suffixes.insert(view.circle_id, view.dns_suffix);
                    }
                }
                flx_core::compact_sort(&mut names);
                (names, suffixes)
            };
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                json!({
                    "state_version": sv, "entries": stats.cache_entries,
                    "max_entries": stats.cache_capacity, "hits": stats.cache_hits,
                    "misses": stats.cache_misses, "flushes": stats.cache_flushes,
                    "poison_blocked": poison_blocked,
                    "expired_evicted": stats.cache_expired_evicted,
                    "magic_dns_circles": &magic_dns_circles,
                    "magic_dns_suffixes": &magic_dns_suffixes,
                    "fake_ip_entries": stats.fake_ip_entries,
                    "fake_ip_capacity": stats.fake_ip_capacity,
                }),
            )
        }
        1 => {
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
                .audit_mutation(&actor, "dns_flush_cache", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    json!({
                        "state_version": sv, "scope": scope, "domain": domain,
                        "circle_id": circle_id, "flushed_count": flushed_count,
                        "remaining_entries": remaining_entries,
                    }),
                ),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        _ => {
            let (canonical, req_circle, answer_ips) = match parse_explain_params(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let effective_circle = req_circle.as_deref().unwrap_or(PERSONAL_CIRCLE_ID);
            let decision = classify_split_route(rt, &canonical, effective_circle).await;
            let (blocked_ips, sanitized_ips) = sanitize_answer_ips(rt, decision.route, answer_ips);
            let poisoned = !blocked_ips.is_empty();
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                json!({
                    "state_version": sv, "domain": canonical, "route": decision.route,
                    "reason": decision.reason, "circle_id": effective_circle,
                    "target_circle_id": decision.target_circle_id,
                    "magic_dns_allowed": decision.magic_dns_allowed,
                    "resolved_ip": decision.resolved_ip,
                    "matched_service_pack": decision.matched_service_pack,
                    "upstreams": &decision.upstreams, "poisoned": poisoned,
                    "blocked_ips": &blocked_ips, "sanitized_ips": &sanitized_ips,
                    "poison_blocked_delta": blocked_ips.len(),
                }),
            )
        }
    }
}
