//! Capability 4: Deterministic smart model router (`BrainModelRouter`).

use std::collections::HashMap;
use std::time::Instant;

use serde_json::Value;

use crate::config::OutboundNode;
use crate::host::extract_canonical_host;
use crate::routing::{
    AdaptiveNodeScorer, DEFAULT_LADDER_SCOPE, GroupSelectionOutcome, OutagePolicy,
    OutboundGroupStore, ProtocolLadder, ProtocolTier,
};

use super::BrainError;
use super::guard::{validate_strict_brain_slug, validate_trimmed_non_empty};
use super::router_tables::classify_provider;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BrainRouteMode {
    #[default]
    Auto,
    Direct,
    Flx,
}

impl BrainRouteMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "auto" => Some(Self::Auto),
            "direct" => Some(Self::Direct),
            "flx" => Some(Self::Flx),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrainRouteTarget {
    Direct,
    FlxProxy,
    LocalOnly,
}

impl BrainRouteTarget {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::FlxProxy => "flx_proxy",
            Self::LocalOnly => "local_only",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrainProviderRegion {
    Local,
    DomesticCn,
    Overseas,
    Unknown,
}

impl BrainProviderRegion {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::DomesticCn => "domestic_cn",
            Self::Overseas => "overseas",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BrainRouteQuery {
    pub model: Option<String>,
    pub endpoint: Option<String>,
    pub override_mode: BrainRouteMode,
    pub outbound_group_id: Option<String>,
    pub scope: Option<String>,
    pub privacy_sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainRouteDecision {
    pub target: BrainRouteTarget,
    pub region: BrainProviderRegion,
    pub matched_provider: &'static str,
    pub canonical_host: Option<String>,
    pub selected_outbound: Option<String>,
    pub outbound_group_id: Option<String>,
    pub strict_hold_enforced: bool,
    pub blocked: bool,
    pub ladder_tier: Option<ProtocolTier>,
    pub reason: &'static str,
}

impl BrainRouteDecision {
    #[inline(never)]
    pub fn to_json(&self) -> Value {
        crate::cjson!({
            "target": self.target.as_str(),
            "region": self.region.as_str(),
            "matched_provider": self.matched_provider,
            "canonical_host": self.canonical_host,
            "selected_outbound": self.selected_outbound,
            "outbound_group_id": self.outbound_group_id,
            "strict_hold_enforced": self.strict_hold_enforced,
            "blocked": self.blocked,
            "ladder_tier": self.ladder_tier,
            "reason": self.reason,
        })
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BrainModelRouter;

impl BrainModelRouter {
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn evaluate_at(
        query: &BrainRouteQuery,
        groups: &OutboundGroupStore,
        scorer: &AdaptiveNodeScorer,
        ladder: &ProtocolLadder,
        nodes: &[OutboundNode],
        default_outbound: Option<&str>,
        now: Instant,
    ) -> Result<BrainRouteDecision, BrainError> {
        if query.model.is_none() && query.endpoint.is_none() {
            return Err(BrainError::InvalidArgument("model"));
        }
        if let Some(ref m) = query.model {
            validate_trimmed_non_empty("model", m, 128)?;
        }
        if let Some(ref gid) = query.outbound_group_id {
            validate_strict_brain_slug("outbound_group_id", gid)?;
        }
        if let Some(ref sc) = query.scope {
            validate_strict_brain_slug("scope", sc)?;
        }
        let canonical_host = match query.endpoint.as_deref() {
            Some(ep) => {
                validate_trimmed_non_empty("endpoint", ep, 256)?;
                let h = extract_canonical_host(ep)
                    .map_err(|_| BrainError::InvalidArgument("endpoint"))?;
                Some(h.to_ascii_lowercase())
            }
            None => None,
        };

        let (region, provider) =
            classify_provider(query.model.as_deref(), canonical_host.as_deref());

        if query.privacy_sensitive {
            return Ok(simple_decision(
                BrainRouteTarget::LocalOnly,
                region,
                provider,
                canonical_host,
                Some("local"),
                "privacy_sensitive_local_only",
            ));
        }

        let target = if region == BrainProviderRegion::Local {
            BrainRouteTarget::LocalOnly
        } else {
            match query.override_mode {
                BrainRouteMode::Direct => BrainRouteTarget::Direct,
                BrainRouteMode::Flx => BrainRouteTarget::FlxProxy,
                BrainRouteMode::Auto => match region {
                    BrainProviderRegion::DomesticCn => BrainRouteTarget::Direct,
                    BrainProviderRegion::Overseas | BrainProviderRegion::Unknown => {
                        BrainRouteTarget::FlxProxy
                    }
                    BrainProviderRegion::Local => BrainRouteTarget::LocalOnly,
                },
            }
        };

        if target == BrainRouteTarget::LocalOnly {
            return Ok(simple_decision(
                target,
                region,
                provider,
                canonical_host,
                Some("local"),
                "local_model_zero_egress",
            ));
        }

        if target == BrainRouteTarget::Direct {
            let reason = if query.override_mode == BrainRouteMode::Direct {
                "user_override_direct"
            } else {
                "cn_model_direct"
            };
            return Ok(simple_decision(
                target,
                region,
                provider,
                canonical_host,
                Some("direct"),
                reason,
            ));
        }

        let group_opt = match query.outbound_group_id.as_deref() {
            Some(gid) => Some(
                groups
                    .get_group(gid)
                    .ok_or(BrainError::InvalidArgument("outbound_group_id"))?,
            ),
            None => None,
        };
        let eff_scope = query
            .scope
            .as_deref()
            .or(query.outbound_group_id.as_deref())
            .unwrap_or(DEFAULT_LADDER_SCOPE);
        let pool_ids = group_opt.map(|g| g.node_ids.as_slice());
        let outage_policy = group_opt.map(|g| g.outage_policy);
        let ladder_view = ladder.status_snapshot_at(
            eff_scope,
            pool_ids,
            outage_policy,
            nodes,
            scorer,
            default_outbound,
            now,
        );

        if let Some(group) = group_opt {
            let empty_rtt: HashMap<String, u64> = HashMap::new();
            let outcome = groups
                .select_node_at(
                    &group.group_id,
                    scorer,
                    nodes,
                    &empty_rtt,
                    default_outbound,
                    None,
                    now,
                )
                .map_err(|_| BrainError::InvalidArgument("outbound_group_id"))?;
            let (selected_outbound, strict_hold_enforced, blocked, reason) = match outcome {
                GroupSelectionOutcome::Selected { selected_node, .. } => (
                    Some(selected_node),
                    group.outage_policy == OutagePolicy::StrictHold,
                    false,
                    "overseas_flx_bound_group",
                ),
                GroupSelectionOutcome::FallbackToDefault { selected_node, .. } => (
                    Some(selected_node),
                    false,
                    false,
                    "overseas_flx_group_fallback_default",
                ),
                GroupSelectionOutcome::GroupAllUnavailable { strict_hold, .. } => {
                    (None, strict_hold, true, "group_all_unavailable_strict_hold")
                }
            };
            return Ok(BrainRouteDecision {
                target,
                region,
                matched_provider: provider,
                canonical_host,
                selected_outbound,
                outbound_group_id: Some(group.group_id.clone()),
                strict_hold_enforced,
                blocked,
                ladder_tier: Some(ladder_view.active_tier),
                reason,
            });
        }

        let selected = ladder_view
            .selected_node
            .or_else(|| default_outbound.map(String::from));
        Ok(BrainRouteDecision {
            target,
            region,
            matched_provider: provider,
            canonical_host,
            selected_outbound: selected,
            outbound_group_id: None,
            strict_hold_enforced: false,
            blocked: false,
            ladder_tier: Some(ladder_view.active_tier),
            reason: if query.override_mode == BrainRouteMode::Flx {
                "user_override_flx"
            } else {
                "overseas_model_flx"
            },
        })
    }
}

#[inline(never)]
fn simple_decision(
    target: BrainRouteTarget,
    region: BrainProviderRegion,
    provider: &'static str,
    canonical_host: Option<String>,
    selected_outbound: Option<&str>,
    reason: &'static str,
) -> BrainRouteDecision {
    BrainRouteDecision {
        target,
        region,
        matched_provider: provider,
        canonical_host,
        selected_outbound: selected_outbound.map(String::from),
        outbound_group_id: None,
        strict_hold_enforced: false,
        blocked: false,
        ladder_tier: None,
        reason,
    }
}
