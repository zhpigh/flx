//! V1 Remote Rule-Sets CRUD & GeoSite configuration RPC handlers:
//! `ruleset.list`, `ruleset.upsert`, `ruleset.remove`, `ruleset.refresh`, `ruleset.set_geosite`.

use flx_core::cjson as json;
use flx_core::{
    GuardrailError, JsonObj, RulesetAutoUpdate, RulesetBehavior, RulesetFormat,
    count_ruleset_entries, sanitize_sync_error,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_proto::BootstrapResolver;
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave18_pair::{now_unix_secs, require_human_trusted};
use crate::runtime::DaemonRuntime;
use crate::sub_fetch::fetch_bytes_hardened;

const MAX_RULESET_FETCH_BYTES: usize = 8 * 1024 * 1024;

pub(crate) async fn handle_ruleset_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    match op {
        0 => Box::pin(handle_ruleset_list(rt, cat, loc, p)).await,
        1 => Box::pin(handle_ruleset_upsert(rt, cat, loc, p)).await,
        2 => Box::pin(handle_ruleset_remove(rt, cat, loc, p)).await,
        3 => Box::pin(handle_ruleset_refresh(rt, cat, loc, p)).await,
        _ => Box::pin(handle_ruleset_set_geosite(rt, cat, loc, p)).await,
    }
}

async fn handle_ruleset_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "ruleset.list";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let sv = rt.state_version().await;
    let store = rt.v1.rulesets.read().await.clone();
    let live_geo = rt.wave18.geo_pack.snapshot().status_view();
    let geosite_version = if !live_geo.pack_version.is_empty() && store.geosite_version == "builtin"
    {
        live_geo.pack_version
    } else {
        store.geosite_version
    };
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "geosite_version": geosite_version,
            "geosite_url": store.geosite_url,
            "auto_update": store.auto_update,
            "remote_sets": store.remote_sets,
        }),
    )
}

async fn handle_ruleset_upsert(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "ruleset.upsert";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(&["id", "name", "url", "behavior", "format"], RPC_META_KEYS)
    {
        return err_env(cat, loc, STEP, err);
    }
    let parsed = (|| -> Result<_, GuardrailError> {
        let id = obj.opt_str("id")?;
        let name = obj.req_str("name")?;
        let url = obj.req_str("url")?;
        let behavior = obj
            .opt_str("behavior")?
            .map(|s| RulesetBehavior::parse(&s))
            .transpose()?;
        let format = obj
            .opt_str("format")?
            .map(|s| RulesetFormat::parse(&s))
            .transpose()?;
        Ok((id, name, url, behavior, format))
    })();
    let (id, name, url, behavior, format) = match parsed {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let (entry, all_sets) = {
        let mut guard = rt.v1.rulesets.write().await;
        let mut next = guard.clone();
        let entry = match next.upsert(id.as_deref(), &name, &url, behavior, format) {
            Ok(e) => e,
            Err(err) => return err_env(cat, loc, STEP, err),
        };
        if let Err(e) = rt.v1.persist_rulesets_if_configured(&next) {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("rulesets", &e),
            );
        }
        *guard = next;
        (entry, guard.remote_sets.clone())
    };

    let detail = format!(
        "id={},behavior={},format={}",
        entry.id,
        entry.behavior.as_str(),
        entry.format.as_str()
    );
    match rt
        .audit_mutation(&actor, "ruleset_upsert", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "ruleset": entry,
                "remote_sets": all_sets,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_ruleset_remove(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "ruleset.remove";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(&["id"], RPC_META_KEYS) {
        return err_env(cat, loc, STEP, err);
    }
    let id = match obj.req_str("id") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let (removed, remaining) = {
        let mut guard = rt.v1.rulesets.write().await;
        let mut next = guard.clone();
        let removed = match next.remove(&id) {
            Ok(r) => r,
            Err(err) => return err_env(cat, loc, STEP, err),
        };
        if let Err(e) = rt.v1.persist_rulesets_if_configured(&next) {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("rulesets", &e),
            );
        }
        *guard = next;
        (removed, guard.remote_sets.len())
    };
    let detail = format!("id={},remaining={remaining}", removed.id);
    match rt
        .audit_mutation(&actor, "ruleset_remove", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "removed_id": removed.id,
                "count": remaining,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_ruleset_refresh(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "ruleset.refresh";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, true) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(&["id", "timeout_secs"], RPC_META_KEYS) {
        return err_env(cat, loc, STEP, err);
    }
    let filter_id = match obj.opt_str("id") {
        Ok(v) => v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let timeout_secs = obj
        .opt_u64("timeout_secs")
        .ok()
        .flatten()
        .unwrap_or(15)
        .clamp(1, 60);

    let targets = {
        let guard = rt.v1.rulesets.read().await;
        match filter_id {
            Some(ref id) => match guard.remote_sets.iter().find(|r| r.id == *id).cloned() {
                Some(entry) => vec![entry],
                None => return err_env(cat, loc, STEP, GuardrailError::not_found(id)),
            },
            None => guard.remote_sets.clone(),
        }
    };

    let resolver = BootstrapResolver::global();
    let allow_lb = rt.allow_loopback_sub_fetch();
    let mut refreshed = 0usize;
    let mut failed = 0usize;
    let mut outcomes = Vec::with_capacity(targets.len());

    for item in targets {
        let now = now_unix_secs();
        match fetch_bytes_hardened(
            &item.url,
            MAX_RULESET_FETCH_BYTES,
            timeout_secs,
            allow_lb,
            &resolver,
        )
        .await
        {
            Ok(fetched) => {
                let count = count_ruleset_entries(&fetched.body, item.format);
                outcomes.push((item.id, Some(count), now, None));
                refreshed += 1;
            }
            Err(err) => {
                let msg = err
                    .diagnostic
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", err.code));
                outcomes.push((item.id, None, now, sanitize_sync_error(Some(&msg))));
                failed += 1;
            }
        }
    }

    let remote_sets = {
        let mut guard = rt.v1.rulesets.write().await;
        for (id, count, updated_at, sync_err) in outcomes {
            let _ = guard.record_refresh(&id, count, updated_at, sync_err);
        }
        if let Err(e) = rt.v1.persist_rulesets_if_configured(&guard) {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("rulesets", &e),
            );
        }
        guard.remote_sets.clone()
    };

    let detail = format!("refreshed={refreshed},failed={failed}");
    match rt
        .audit_mutation(&actor, "ruleset_refresh", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "refreshed": refreshed,
                "failed": failed,
                "remote_sets": remote_sets,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_ruleset_set_geosite(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "ruleset.set_geosite";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(&["url", "auto_update"], RPC_META_KEYS) {
        return err_env(cat, loc, STEP, err);
    }
    let url = match obj.opt_str("url") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let auto_update = match obj.opt_str("auto_update") {
        Ok(Some(s)) => match RulesetAutoUpdate::parse(&s) {
            Ok(a) => Some(a),
            Err(err) => return err_env(cat, loc, STEP, err),
        },
        Ok(None) => None,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let store = {
        let mut guard = rt.v1.rulesets.write().await;
        let mut next = guard.clone();
        if let Err(err) = next.set_geosite(url.as_deref(), auto_update) {
            return err_env(cat, loc, STEP, err);
        }
        if let Err(e) = rt.v1.persist_rulesets_if_configured(&next) {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("rulesets", &e),
            );
        }
        *guard = next;
        guard.clone()
    };
    let detail = format!("auto_update={}", store.auto_update.as_str());
    match rt
        .audit_mutation(&actor, "ruleset_set_geosite", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "geosite_version": store.geosite_version,
                "geosite_url": store.geosite_url,
                "auto_update": store.auto_update,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}
