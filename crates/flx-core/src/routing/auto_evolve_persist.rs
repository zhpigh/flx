//! RSI #09 `0600` atomic persistence, `.bak` recovery, and target sanitization for
//! `AutoEvolveRoutingEngine` (zero plaintext secrets stored).

use std::path::Path;

use serde_json::Value;

use crate::cjson as json;

use crate::config::{
    ConfigError, LoadRecoveryMeta, is_reserved_outbound_name, read_regular_file_nofollow,
    write_atomic_restricted_file_checked,
};
use crate::routing::auto_evolve::AutoEvolveRoutingEngine;
use crate::routing::auto_evolve_types::{
    ExitStats, MAX_AUTO_EVOLVE_EXITS_PER_TARGET, MAX_AUTO_EVOLVE_LOSS_BPS, MAX_AUTO_EVOLVE_TARGETS,
    TargetEntry, parse_protocol_tier,
};
use crate::routing::endpoint::parse_target_endpoint;
use crate::routing::protocol_ladder_types::ProtocolTier;
use crate::safety::GuardrailError;
use crate::vec_map::VecMap;

#[derive(Debug, Clone)]
pub(crate) struct PersistedExitStats {
    pub(crate) exit_name: String,
    pub(crate) ladder_tier: String,
    pub(crate) ewma_ttfb_ms: u32,
    pub(crate) ewma_loss_bps: u16,
    pub(crate) total_rst_count: u64,
    pub(crate) dpi_hits: u32,
    pub(crate) sample_count: u64,
    pub(crate) score: u32,
    pub(crate) updated_at: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct PersistedEvolveEntry {
    pub(crate) target: String,
    pub(crate) best_exit: String,
    pub(crate) ladder_tier: String,
    pub(crate) score: u32,
    pub(crate) ttfb_ms: u32,
    pub(crate) loss_bps: u16,
    pub(crate) rst_count: u64,
    pub(crate) dpi_hits: u32,
    pub(crate) sample_count: u64,
    pub(crate) switch_count: u64,
    pub(crate) failover_count: u64,
    pub(crate) reason: String,
    pub(crate) updated_at: u64,
    pub(crate) exits: Vec<PersistedExitStats>,
}

/// Canonicalize an auto-evolve target into either `app:<name>` or bare canonical hostname/IP.
/// Strips URL credentials (`user:pass@`), paths, query strings, and fragments.
#[inline(never)]
pub(crate) fn sanitize_evolve_target(raw: &str) -> Result<String, GuardrailError> {
    if raw.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "target",
            "target must not contain control characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err(GuardrailError::invalid_argument(
            "target",
            "target must be 1..=253 printable bytes",
        ));
    }
    if let Some(rest) = trimmed
        .strip_prefix("app:")
        .or_else(|| trimmed.strip_prefix("APP:"))
        .or_else(|| trimmed.strip_prefix("App:"))
    {
        let app = rest.trim().to_ascii_lowercase();
        let valid = !app.is_empty()
            && app.len() <= 64
            && app
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b' '));
        if !valid {
            return Err(GuardrailError::invalid_argument(
                "target",
                "app target must be 1..=64 safe ASCII identifier chars",
            ));
        }
        return Ok(format!("app:{app}"));
    }
    let parsed = parse_target_endpoint(trimmed)?;
    Ok(parsed.host)
}

#[inline(never)]
fn parse_auto_evolve_bytes(raw: &[u8]) -> Result<(bool, Vec<PersistedEvolveEntry>), ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let me = |e: GuardrailError| ConfigError::ParseError(e.to_string());
    let o = crate::JsonObj::from_value(&val, false).map_err(me)?;
    let _version = o.req_u32("version").map_err(me)?;
    let enabled = o.opt_bool("enabled").map_err(me)?.unwrap_or(true);
    let mut entries = Vec::new();
    match o.get("entries") {
        None | Some(Value::Null) => {}
        Some(Value::Array(arr)) => {
            for item in arr.iter().take(MAX_AUTO_EVOLVE_TARGETS) {
                let eo = crate::JsonObj::from_value(item, false).map_err(me)?;
                let target =
                    sanitize_evolve_target(&eo.req_str("target").map_err(me)?).map_err(me)?;
                let best_exit = eo.req_str("best_exit").map_err(me)?;
                if best_exit.is_empty() || is_reserved_outbound_name(&best_exit) {
                    continue;
                }
                let mut exits = Vec::new();
                if let Some(Value::Array(ex_arr)) = eo.get("exits") {
                    for ex_v in ex_arr.iter().take(MAX_AUTO_EVOLVE_EXITS_PER_TARGET) {
                        let xo = crate::JsonObj::from_value(ex_v, false).map_err(me)?;
                        let exit_name = xo.req_str("exit_name").map_err(me)?;
                        if exit_name.is_empty() || is_reserved_outbound_name(&exit_name) {
                            continue;
                        }
                        exits.push(PersistedExitStats {
                            exit_name,
                            ladder_tier: xo
                                .opt_str("ladder_tier")
                                .map_err(me)?
                                .unwrap_or_else(|| "stealth_tcp_utls".to_string()),
                            ewma_ttfb_ms: xo.opt_u64("ewma_ttfb_ms").map_err(me)?.unwrap_or(100)
                                as u32,
                            ewma_loss_bps: xo
                                .opt_u64("ewma_loss_bps")
                                .map_err(me)?
                                .unwrap_or(0)
                                .min(u64::from(MAX_AUTO_EVOLVE_LOSS_BPS))
                                as u16,
                            total_rst_count: xo
                                .opt_u64("total_rst_count")
                                .map_err(me)?
                                .unwrap_or(0),
                            dpi_hits: xo.opt_u64("dpi_hits").map_err(me)?.unwrap_or(0) as u32,
                            sample_count: xo.opt_u64("sample_count").map_err(me)?.unwrap_or(1),
                            score: xo.opt_u64("score").map_err(me)?.unwrap_or(0) as u32,
                            updated_at: xo.opt_u64("updated_at").map_err(me)?.unwrap_or(0),
                        });
                    }
                }
                entries.push(PersistedEvolveEntry {
                    target,
                    best_exit,
                    ladder_tier: eo
                        .opt_str("ladder_tier")
                        .map_err(me)?
                        .unwrap_or_else(|| "stealth_tcp_utls".to_string()),
                    score: eo.opt_u64("score").map_err(me)?.unwrap_or(0) as u32,
                    ttfb_ms: eo.opt_u64("ttfb_ms").map_err(me)?.unwrap_or(100) as u32,
                    loss_bps: eo
                        .opt_u64("loss_bps")
                        .map_err(me)?
                        .unwrap_or(0)
                        .min(u64::from(MAX_AUTO_EVOLVE_LOSS_BPS))
                        as u16,
                    rst_count: eo.opt_u64("rst_count").map_err(me)?.unwrap_or(0),
                    dpi_hits: eo.opt_u64("dpi_hits").map_err(me)?.unwrap_or(0) as u32,
                    sample_count: eo.opt_u64("sample_count").map_err(me)?.unwrap_or(1),
                    switch_count: eo.opt_u64("switch_count").map_err(me)?.unwrap_or(0),
                    failover_count: eo.opt_u64("failover_count").map_err(me)?.unwrap_or(0),
                    reason: eo
                        .opt_str("reason")
                        .map_err(me)?
                        .unwrap_or_else(|| "restored".to_string()),
                    updated_at: eo.opt_u64("updated_at").map_err(me)?.unwrap_or(0),
                    exits,
                });
            }
        }
        Some(_) => return Err(ConfigError::ParseError("invalid entries array".into())),
    }
    Ok((enabled, entries))
}

fn is_valid_auto_evolve_bytes(raw: &[u8]) -> bool {
    parse_auto_evolve_bytes(raw).is_ok()
}

/// Atomically persist `AutoEvolveRoutingEngine` state (`0600` + `.bak`, zero secrets).
#[inline(never)]
pub fn save_auto_evolve_atomic(
    path: &Path,
    engine: &AutoEvolveRoutingEngine,
) -> Result<(), ConfigError> {
    let (enabled, entries) = engine.export_persisted();
    let arr: Vec<Value> = entries
        .into_iter()
        .map(|e| {
            let exits: Vec<Value> = e
                .exits
                .into_iter()
                .map(|x| {
                    json!({
                        "exit_name": x.exit_name, "ladder_tier": x.ladder_tier,
                        "ewma_ttfb_ms": x.ewma_ttfb_ms, "ewma_loss_bps": x.ewma_loss_bps,
                        "total_rst_count": x.total_rst_count, "dpi_hits": x.dpi_hits,
                        "sample_count": x.sample_count, "score": x.score,
                        "updated_at": x.updated_at,
                    })
                })
                .collect();
            json!({
                "target": e.target, "best_exit": e.best_exit, "ladder_tier": e.ladder_tier,
                "score": e.score, "ttfb_ms": e.ttfb_ms, "loss_bps": e.loss_bps,
                "rst_count": e.rst_count, "dpi_hits": e.dpi_hits, "sample_count": e.sample_count,
                "switch_count": e.switch_count, "failover_count": e.failover_count,
                "reason": e.reason, "updated_at": e.updated_at, "exits": exits,
            })
        })
        .collect();
    let doc = json!({ "version": 1u32, "enabled": enabled, "entries": arr });
    let body = crate::to_compact_json_string(&doc)?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_auto_evolve_bytes)
}

/// Load persisted `AutoEvolveRoutingEngine` state with `.bak` recovery.
pub fn load_auto_evolve_with_recovery(
    path: &Path,
    engine: &AutoEvolveRoutingEngine,
) -> Result<LoadRecoveryMeta, ConfigError> {
    let ((enabled, entries), meta) = crate::config::persistence::load_file_with_bak_recovery(
        path,
        "primary auto-evolve file missing",
        || (true, Vec::new()),
        |p| {
            let raw = read_regular_file_nofollow(p)?;
            let parsed = parse_auto_evolve_bytes(&raw)?;
            Ok((parsed, 0))
        },
    )?;
    if !entries.is_empty() || !enabled {
        engine.restore_persisted(enabled, entries);
    }
    Ok(meta)
}

pub(crate) fn export_entries(entries: &VecMap<String, TargetEntry>) -> Vec<PersistedEvolveEntry> {
    entries
        .iter()
        .map(|(target, e)| PersistedEvolveEntry {
            target: target.clone(),
            best_exit: e.best_exit.clone(),
            ladder_tier: e.ladder_tier.as_str().to_string(),
            score: e.score,
            ttfb_ms: e.ttfb_ms,
            loss_bps: e.loss_bps,
            rst_count: e.rst_count,
            dpi_hits: e.dpi_hits,
            sample_count: e.sample_count,
            switch_count: e.switch_count,
            failover_count: e.failover_count,
            reason: e.reason.clone(),
            updated_at: e.updated_at,
            exits: e
                .exits
                .iter()
                .map(|(name, s)| PersistedExitStats {
                    exit_name: name.clone(),
                    ladder_tier: s.ladder_tier.as_str().to_string(),
                    ewma_ttfb_ms: s.ewma_ttfb_ms,
                    ewma_loss_bps: s.ewma_loss_bps,
                    total_rst_count: s.total_rst_count,
                    dpi_hits: s.dpi_hits,
                    sample_count: s.sample_count,
                    score: s.score,
                    updated_at: s.updated_at,
                })
                .collect(),
        })
        .collect()
}

pub(crate) fn restore_entries(
    dst: &mut VecMap<String, TargetEntry>,
    tick: &mut u64,
    cap: usize,
    entries: Vec<PersistedEvolveEntry>,
) {
    dst.clear();
    for item in entries.into_iter().take(cap) {
        *tick = tick.saturating_add(1);
        let cur_tick = *tick;
        let mut exits = VecMap::new();
        for ex in item
            .exits
            .into_iter()
            .take(MAX_AUTO_EVOLVE_EXITS_PER_TARGET)
        {
            exits.insert(
                ex.exit_name,
                ExitStats {
                    ladder_tier: parse_protocol_tier(&ex.ladder_tier)
                        .unwrap_or(ProtocolTier::StealthTcpUtls),
                    ewma_ttfb_ms: ex.ewma_ttfb_ms.max(1),
                    ewma_loss_bps: ex.ewma_loss_bps.min(MAX_AUTO_EVOLVE_LOSS_BPS),
                    total_rst_count: ex.total_rst_count,
                    consecutive_rsts: 0,
                    dpi_hits: ex.dpi_hits,
                    strike_count: 0,
                    sample_count: ex.sample_count,
                    score: ex.score,
                    cooldown_until_ms: 0,
                    updated_at: ex.updated_at,
                },
            );
        }
        dst.insert(
            item.target,
            TargetEntry {
                best_exit: item.best_exit,
                ladder_tier: parse_protocol_tier(&item.ladder_tier)
                    .unwrap_or(ProtocolTier::StealthTcpUtls),
                score: item.score,
                ttfb_ms: item.ttfb_ms.max(1),
                loss_bps: item.loss_bps.min(MAX_AUTO_EVOLVE_LOSS_BPS),
                rst_count: item.rst_count,
                dpi_hits: item.dpi_hits,
                sample_count: item.sample_count,
                switch_count: item.switch_count,
                failover_count: item.failover_count,
                strict_hold_active: false,
                last_switch_ms: 0,
                reason: item.reason,
                updated_at: item.updated_at,
                last_touched_tick: cur_tick,
                exits,
            },
        );
    }
}
