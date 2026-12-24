//! Pure-integer scoring, failover candidate selection, and healthy switch hysteresis
//! helpers for `AutoEvolveRoutingEngine`.

use crate::routing::RouteDecision;
use crate::routing::auto_evolve_types::{
    AutoEvolveCandidate, AutoEvolveConfig, AutoEvolveObservation, AutoEvolvePreferenceView,
    AutoEvolveRouteDecision, ExitStats, MAX_AUTO_EVOLVE_EXITS_PER_TARGET, MAX_AUTO_EVOLVE_TARGETS,
    TargetEntry, compute_auto_evolve_score, ewma_u16, ewma_u32, is_valid_proxy_candidate,
};
use crate::routing::protocol_ladder_types::ProtocolTier;
use crate::vec_map::VecMap;

pub(crate) type ChosenFailover = (String, ProtocolTier, u32, u32, u16, u64, u32);

pub(crate) fn ensure_target_entry<'a>(
    entries: &'a mut VecMap<String, TargetEntry>,
    target: &str,
    exit_name: &str,
    obs: &AutoEvolveObservation,
    max_targets: usize,
    tick: u64,
) -> &'a mut TargetEntry {
    if !entries.contains_key(target) {
        while entries.len() >= max_targets {
            let Some(lru) = entries
                .iter()
                .min_by_key(|(_, e)| e.last_touched_tick)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            entries.remove(&lru);
        }
        entries.insert(
            target.to_string(),
            TargetEntry {
                best_exit: exit_name.to_string(),
                ladder_tier: obs.ladder_tier,
                score: 0,
                ttfb_ms: obs.ttfb_ms,
                loss_bps: obs.loss_bps,
                rst_count: 0,
                dpi_hits: 0,
                sample_count: 0,
                switch_count: 0,
                failover_count: 0,
                strict_hold_active: false,
                last_switch_ms: 0,
                reason: "initial_observation".to_string(),
                updated_at: obs.now_ms,
                last_touched_tick: tick,
                exits: VecMap::new(),
            },
        );
    }
    let entry = entries.get_mut(target).expect("target entry inserted");
    entry.last_touched_tick = tick;
    entry.sample_count = entry.sample_count.saturating_add(1);
    entry.updated_at = obs.now_ms;
    if !entry.exits.contains_key(exit_name)
        && entry.exits.len() >= MAX_AUTO_EVOLVE_EXITS_PER_TARGET
        && let Some(evict) = entry
            .exits
            .iter()
            .filter(|(k, _)| k.as_str() != entry.best_exit)
            .min_by_key(|(_, s)| s.updated_at)
            .map(|(k, _)| k.clone())
    {
        entry.exits.remove(&evict);
    }
    entry
}

pub(crate) fn collect_top_preferences(
    entries: &VecMap<String, TargetEntry>,
    top_limit: usize,
) -> Vec<AutoEvolvePreferenceView> {
    let mut prefs: Vec<AutoEvolvePreferenceView> = entries
        .iter()
        .map(|(target, e)| AutoEvolvePreferenceView {
            target: target.clone(),
            best_exit: e.best_exit.clone(),
            ladder_tier: e.ladder_tier,
            score: e.score,
            ttfb_ms: e.ttfb_ms,
            loss_bps: e.loss_bps,
            rst_count: e.rst_count,
            dpi_hits: e.dpi_hits,
            sample_count: e.sample_count,
            switch_count: e.switch_count,
            failover_count: e.failover_count,
            strict_hold_active: e.strict_hold_active,
            reason: e.reason.clone(),
            updated_at: e.updated_at,
        })
        .collect();
    crate::compact_sort_by(&mut prefs, |a, b| {
        b.sample_count
            .cmp(&a.sample_count)
            .then_with(|| b.score.cmp(&a.score))
            .then_with(|| a.target.cmp(&b.target))
    });
    prefs.truncate(top_limit.clamp(1, MAX_AUTO_EVOLVE_TARGETS));
    prefs
}

pub(crate) fn no_evolve_decision(
    base_decision: RouteDecision,
    yielded_to_human_rule: bool,
    reason: &'static str,
) -> AutoEvolveRouteDecision {
    AutoEvolveRouteDecision {
        outbound: base_decision.outbound.clone(),
        base_decision,
        evolve_applied: false,
        yielded_to_human_rule,
        evolved_target: None,
        ladder_tier: None,
        score: None,
        reason,
    }
}

pub(crate) fn update_exit_stats(
    entry: &mut TargetEntry,
    exit_name: &str,
    obs: &AutoEvolveObservation,
    cfg: &AutoEvolveConfig,
) -> (bool, bool, bool, Option<u64>, ProtocolTier) {
    let st = match entry.exits.get_mut(exit_name) {
        Some(existing) => {
            existing.ladder_tier = obs.ladder_tier;
            existing.ewma_ttfb_ms = ewma_u32(existing.ewma_ttfb_ms, obs.ttfb_ms);
            existing.ewma_loss_bps = ewma_u16(existing.ewma_loss_bps, obs.loss_bps);
            existing.sample_count = existing.sample_count.saturating_add(1);
            existing.updated_at = obs.now_ms;
            if obs.rst_count > 0 {
                existing.total_rst_count = existing
                    .total_rst_count
                    .saturating_add(u64::from(obs.rst_count));
                existing.consecutive_rsts = existing.consecutive_rsts.saturating_add(obs.rst_count);
            } else if !obs.dpi_intercepted && obs.loss_bps < cfg.loss_failover_bps {
                existing.consecutive_rsts = 0;
                existing.dpi_hits = existing.dpi_hits.saturating_sub(1);
            }
            if obs.dpi_intercepted {
                existing.dpi_hits = existing.dpi_hits.saturating_add(1);
            }
            existing
        }
        None => {
            entry.exits.insert(
                exit_name.to_string(),
                ExitStats {
                    ladder_tier: obs.ladder_tier,
                    ewma_ttfb_ms: obs.ttfb_ms,
                    ewma_loss_bps: obs.loss_bps,
                    total_rst_count: u64::from(obs.rst_count),
                    consecutive_rsts: obs.rst_count,
                    dpi_hits: u32::from(obs.dpi_intercepted),
                    strike_count: 0,
                    sample_count: 1,
                    score: 0,
                    cooldown_until_ms: 0,
                    updated_at: obs.now_ms,
                },
            );
            entry.exits.get_mut(exit_name).expect("exit just inserted")
        }
    };
    st.score = compute_auto_evolve_score(
        st.ewma_ttfb_ms,
        st.ewma_loss_bps,
        st.consecutive_rsts,
        st.total_rst_count,
        st.dpi_hits,
    );
    let severe_rst = st.consecutive_rsts >= cfg.rst_failover_threshold;
    let severe_loss = obs.loss_bps >= cfg.loss_failover_bps;
    let severe_dpi = obs.dpi_intercepted;
    let severe_failure = severe_rst || severe_loss || severe_dpi;
    let cooldown_until_ms = if severe_failure {
        st.strike_count = st.strike_count.saturating_add(1);
        st.cooldown_until_ms = obs
            .now_ms
            .saturating_add(cfg.compute_cooldown_ms(st.strike_count));
        Some(st.cooldown_until_ms)
    } else {
        None
    };
    (
        severe_failure,
        severe_rst,
        severe_dpi,
        cooldown_until_ms,
        st.ladder_tier,
    )
}

pub(crate) fn evaluate_healthy_switch(
    entry: &mut TargetEntry,
    exit_name: &str,
    now_ms: u64,
    severe_failure: bool,
    cfg: &AutoEvolveConfig,
) -> bool {
    let best_opt = entry.exits.get(&entry.best_exit).cloned();
    let best_cooled = best_opt
        .as_ref()
        .is_some_and(|b| b.cooldown_until_ms > now_ms);
    let best_score = best_opt.as_ref().map_or(0, |b| b.score);
    let obs_stats = entry.exits.get(exit_name).cloned().expect("exit exists");
    let obs_healthy = obs_stats.cooldown_until_ms <= now_ms && !severe_failure;
    if exit_name == entry.best_exit {
        sync_entry_from_exit(entry, exit_name);
        entry.strict_hold_active = false;
        entry.reason = if entry.sample_count == 1 {
            "initial_observation"
        } else {
            "incumbent_healthy"
        }
        .to_string();
        return false;
    }
    if obs_healthy {
        let cd_ok = entry.last_switch_ms == 0
            || now_ms.saturating_sub(entry.last_switch_ms) >= cfg.switch_cooldown_ms;
        let beats = obs_stats.score >= best_score.saturating_add(cfg.hysteresis_margin);
        if best_cooled || (beats && cd_ok) {
            entry.best_exit = exit_name.to_string();
            sync_entry_from_exit(entry, exit_name);
            entry.strict_hold_active = false;
            entry.switch_count = entry.switch_count.saturating_add(1);
            entry.last_switch_ms = now_ms;
            entry.reason = if best_cooled {
                "recovered_onto_healthy_exit"
            } else {
                "lowest_ttfb_best_score"
            }
            .to_string();
            return true;
        }
    }
    false
}

pub(crate) fn sync_entry_from_exit(entry: &mut TargetEntry, exit_name: &str) {
    if let Some(st) = entry.exits.get(exit_name) {
        entry.ladder_tier = st.ladder_tier;
        entry.score = st.score;
        entry.ttfb_ms = st.ewma_ttfb_ms;
        entry.loss_bps = st.ewma_loss_bps;
        entry.rst_count = st.total_rst_count;
        entry.dpi_hits = st.dpi_hits;
    }
}

#[inline(never)]
pub(crate) fn pick_failover_candidate(
    observed: &VecMap<String, ExitStats>,
    candidates: &[AutoEvolveCandidate],
    failed_exit: &str,
    desired_tier: ProtocolTier,
    now_ms: u64,
    strict_hold: bool,
) -> Option<ChosenFailover> {
    let mut best: Option<(bool, u32, ChosenFailover)> = None;
    let mut consider = |name: &str, tier: ProtocolTier, st: Option<&ExitStats>| {
        if name == failed_exit || !is_valid_proxy_candidate(name, strict_hold) {
            return;
        }
        if let Some(s) = st
            && s.cooldown_until_ms > now_ms
        {
            return;
        }
        let meets_tier = tier >= desired_tier;
        let (score, ttfb, loss, rst, dpi) = match st {
            Some(s) => (
                s.score,
                s.ewma_ttfb_ms,
                s.ewma_loss_bps,
                s.total_rst_count,
                s.dpi_hits,
            ),
            None => (8_500, 100, 0, 0, 0),
        };
        let replace = match &best {
            None => true,
            Some((cm, cs, cv)) => {
                (meets_tier, score, std::cmp::Reverse(name))
                    > (*cm, *cs, std::cmp::Reverse(cv.0.as_str()))
            }
        };
        if replace {
            best = Some((
                meets_tier,
                score,
                (name.to_string(), tier, score, ttfb, loss, rst, dpi),
            ));
        }
    };
    for (name, st) in observed.iter() {
        consider(name, st.ladder_tier, Some(st));
    }
    for cand in candidates {
        if !observed.contains_key(&cand.exit_name) {
            consider(&cand.exit_name, cand.ladder_tier, None);
        }
    }
    best.map(|(_, _, val)| val)
}
