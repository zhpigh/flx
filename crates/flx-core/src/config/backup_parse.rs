//! Compact `serde_json::Value` -> `BackupBundle` parser so Fat-LTO dead-strips duplicate
//! `StrRead` `Deserialize` monomorphizations across `Profile`, `OpenAccessConfig`, `RuleSetsStore`,
//! `UserRouteRule`, and `NodePolicy` in `flxctl`.

use serde_json::Value;

use crate::JsonObj;
use crate::config::backup::{
    BackupBundle, BackupCircleRecord, BackupError, BackupMeshMetadata, BackupSubscriptionRecord,
};
use crate::config::open_access::{OpenAccessConfig, parse_open_access_value};
use crate::config::profile_parse::parse_profile_from_value;
use crate::config::sub_opts::SubFetchVia;
use crate::config::{ConfigError, Profile};
use crate::routing::rules_persist::parse_rules_and_policies_from_obj;
use crate::routing::rulesets::{
    MAX_REMOTE_RULESETS, RemoteRuleSetEntry, RuleSetsStore, RulesetAutoUpdate, RulesetBehavior,
    RulesetFormat,
};

pub(crate) fn parse_rulesets_value(val: &Value) -> Result<RuleSetsStore, ConfigError> {
    let obj =
        JsonObj::from_value(val, false).map_err(|e| ConfigError::ParseError(e.to_string()))?;
    let mut store = RuleSetsStore::default();
    if let Ok(Some(v)) = obj.opt_str("geosite_version")
        && !v.trim().is_empty()
    {
        store.geosite_version = v.trim().to_string();
    }
    if let Ok(Some(u)) = obj.opt_str("geosite_url") {
        let _ = store.set_geosite(Some(&u), None);
    }
    if let Ok(Some(a)) = obj.opt_str("auto_update")
        && let Ok(parsed) = RulesetAutoUpdate::parse(&a)
    {
        store.auto_update = parsed;
    }
    if let Some(arr) = obj.get("remote_sets").and_then(Value::as_array) {
        store.remote_sets = arr
            .iter()
            .take(MAX_REMOTE_RULESETS)
            .filter_map(parse_remote_ruleset_entry)
            .collect();
    }
    Ok(store)
}

fn parse_remote_ruleset_entry(val: &Value) -> Option<RemoteRuleSetEntry> {
    let o = JsonObj::from_value(val, false).ok()?;
    let id = o.req_str("id").ok()?;
    let url = o.req_str("url").ok()?;
    if !crate::is_valid_identifier_slug(&id)
        || !(url.starts_with("http://") || url.starts_with("https://"))
    {
        return None;
    }
    let behavior = o
        .opt_str("behavior")
        .ok()
        .flatten()
        .map(|s| RulesetBehavior::parse(&s))
        .transpose()
        .ok()?
        .unwrap_or_default();
    let format = o
        .opt_str("format")
        .ok()
        .flatten()
        .map(|s| RulesetFormat::parse(&s))
        .transpose()
        .ok()?
        .unwrap_or_default();
    Some(RemoteRuleSetEntry {
        id,
        name: o.req_str("name").ok()?,
        url,
        behavior,
        format,
        entry_count: o.opt_u64("entry_count").ok().flatten().unwrap_or(0) as usize,
        updated_at: o.opt_u64("updated_at").ok().flatten().unwrap_or(0),
        sync_error: o.opt_str("sync_error").ok().flatten(),
    })
}

#[inline(never)]
pub(crate) fn parse_backup_bundle_bytes(raw: &[u8]) -> Result<BackupBundle, BackupError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let me = |e: crate::GuardrailError| BackupError::Io(ConfigError::ParseError(e.to_string()));
    let o = JsonObj::from_value(&val, false).map_err(me)?;
    let schema_version = o.req_u32("schema_version").map_err(me)?;
    let created_at_unix = o.req_u64("created_at_unix").map_err(me)?;
    let profile: Profile = match o.get("profile") {
        Some(pv) => parse_profile_from_value(pv)?,
        None => return Err(BackupError::InvalidFormat),
    };
    let (user_rules, node_policies) = parse_rules_and_policies_from_obj(&o, "user_rules")?;

    let mut subscriptions = Vec::new();
    if let Some(arr) = o.opt_array("subscriptions").map_err(me)? {
        for item in arr {
            let so = JsonObj::from_value(item, false).map_err(me)?;
            let fetch_via = match so.opt_str("fetch_via").map_err(me)? {
                Some(s) => SubFetchVia::parse(&s).map_err(me)?,
                None => SubFetchVia::Auto,
            };
            subscriptions.push(BackupSubscriptionRecord {
                group: so.req_str("group").map_err(me)?,
                fetch_url: so.req_str("fetch_url").map_err(me)?,
                node_count: so.req_u64("node_count").map_err(me)? as usize,
                upload_bytes: so.opt_u64("upload_bytes").map_err(me)?,
                download_bytes: so.opt_u64("download_bytes").map_err(me)?,
                total_bytes: so.opt_u64("total_bytes").map_err(me)?,
                expire_unix_secs: so.opt_u64("expire_unix_secs").map_err(me)?,
                last_updated_unix_secs: so.req_u64("last_updated_unix_secs").map_err(me)?,
                auto_refresh_secs: so.req_u64("auto_refresh_secs").map_err(me)?,
                fetch_via,
                user_agent: so
                    .opt_str("user_agent")
                    .map_err(me)?
                    .unwrap_or_else(|| "flx".to_string()),
                sync_error: so.opt_str("sync_error").map_err(me)?,
            });
        }
    }

    let rulesets = match o.get("rulesets") {
        None | Some(Value::Null) => RuleSetsStore::default(),
        Some(rv) => parse_rulesets_value(rv)?,
    };

    let mut circles = Vec::new();
    if let Some(arr) = o.opt_array("circles").map_err(me)? {
        for item in arr {
            let co = JsonObj::from_value(item, false).map_err(me)?;
            circles.push(BackupCircleRecord {
                circle_id: co.req_str("circle_id").map_err(me)?,
                display_name: co.req_str("display_name").map_err(me)?,
                enabled: co.req_bool("enabled").map_err(me)?,
            });
        }
    }

    let mesh_identity = match o.get("mesh_identity") {
        None | Some(Value::Null) => BackupMeshMetadata::default(),
        Some(mv) => {
            let mo = JsonObj::from_value(mv, false).map_err(me)?;
            BackupMeshMetadata {
                local_node_id: mo.req_str("local_node_id").map_err(me)?,
                local_pubkey_fingerprint: mo.req_str("local_pubkey_fingerprint").map_err(me)?,
                self_device_name: mo.req_str("self_device_name").map_err(me)?,
                shields_up: mo.opt_bool("shields_up").map_err(me)?.unwrap_or(false),
                allow_exit_node: mo.opt_bool("allow_exit_node").map_err(me)?.unwrap_or(false),
                share_local_subnet: mo
                    .opt_bool("share_local_subnet")
                    .map_err(me)?
                    .unwrap_or(false),
                subnet_cidrs: mo
                    .opt_str_vec("subnet_cidrs")
                    .map_err(me)?
                    .unwrap_or_default(),
                custom_relay_url: mo.opt_str("custom_relay_url").map_err(me)?,
            }
        }
    };

    let open_access = match o.get("open_access") {
        None | Some(Value::Null) => OpenAccessConfig::default(),
        Some(ov) => parse_open_access_value(ov)?,
    };

    let preferences = o.get("preferences").cloned().unwrap_or(Value::Null);

    Ok(BackupBundle {
        schema_version,
        created_at_unix,
        profile,
        user_rules,
        node_policies,
        subscriptions,
        rulesets,
        circles,
        mesh_identity,
        open_access,
        preferences,
    })
}
