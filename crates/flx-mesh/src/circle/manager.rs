//! `CircleManager` — stateful sovereign multi-circle registry and lifecycle manager.

use flx_core::VecMap;
use std::collections::BTreeSet;

use flx_core::{Actor, is_valid_identifier_slug, is_valid_peer_id};

use crate::circle::crypto::{
    CircleLocalSeed, CircleRootKey, allocate_circle_subnet_slot, build_circle_peer_fqdn,
    circle_dns_suffix, circle_gateway_ip, circle_subnet_cidr, derive_circle_peer_ip,
    generate_entropy_32, validate_circle_slug,
};
use crate::circle::{
    BridgeRule, CircleError, CirclePeer, CircleView, IsolationPolicy, MAX_BRIDGE_RULES,
    MAX_CIRCLE_DISPLAY_NAME_LEN, MAX_CIRCLES, MAX_PEERS_PER_CIRCLE, PERSONAL_CIRCLE_DISPLAY_NAME,
    PERSONAL_CIRCLE_ID, VpnSharePolicy,
};

#[derive(Debug, Clone)]
pub(super) struct CircleState {
    pub(super) circle_id: String,
    pub(super) display_name: String,
    pub(super) owner_actor: String,
    pub(super) enabled: bool,
    pub(super) root_key: CircleRootKey,
    pub(super) root_key_id: String,
    pub(super) pair_code_id: String,
    pub(super) subnet_slot: u8,
    pub(super) dns_suffix: String,
    pub(super) isolation_policy: IsolationPolicy,
    pub(super) vpn_share_policy: VpnSharePolicy,
    pub(super) peers: VecMap<String, CirclePeer>,
}

impl CircleState {
    pub(super) fn to_view(&self) -> CircleView {
        CircleView {
            circle_id: self.circle_id.clone(),
            display_name: self.display_name.clone(),
            owner_actor: self.owner_actor.clone(),
            enabled: self.enabled,
            root_key_id: self.root_key_id.clone(),
            pair_code_id: self.pair_code_id.clone(),
            subnet_slot: self.subnet_slot,
            subnet_cidr: circle_subnet_cidr(self.subnet_slot),
            gateway_ip: circle_gateway_ip(self.subnet_slot),
            dns_suffix: self.dns_suffix.clone(),
            isolation_policy: self.isolation_policy,
            vpn_share_policy: self.vpn_share_policy.clone(),
            peer_count: self.peers.len(),
            peers: self.peers.values().cloned().collect(),
        }
    }
}

/// Manages independent sovereign device circles with cryptographic & routing hard isolation.
#[derive(Debug, Clone)]
pub struct CircleManager {
    local_seed: CircleLocalSeed,
    pub(super) circles: VecMap<String, CircleState>,
    pub(super) slot_to_circle: VecMap<u8, String>,
    pub(super) bridges: Vec<BridgeRule>,
}

impl Default for CircleManager {
    fn default() -> Self {
        Self::new()
    }
}

impl CircleManager {
    /// Fallibly create a new manager pre-populated with the built-in `personal` circle (fail-closed CSPRNG).
    pub fn try_new() -> Result<Self, CircleError> {
        let seed = generate_entropy_32()?;
        Self::try_with_seed(seed)
    }

    /// Create a new manager pre-populated with the built-in `personal` circle.
    pub fn new() -> Self {
        Self::try_new().expect("OS CSPRNG unavailable for CircleManager initialization")
    }

    /// Fallibly create a manager with an explicit local sovereign seed.
    pub fn try_with_seed(local_seed: [u8; 32]) -> Result<Self, CircleError> {
        let mut mgr = Self {
            local_seed: CircleLocalSeed::from_bytes(local_seed),
            circles: VecMap::new(),
            slot_to_circle: VecMap::new(),
            bridges: Vec::new(),
        };
        let system_owner = Actor::Human("owner".to_string());
        mgr.create_circle(
            PERSONAL_CIRCLE_ID,
            PERSONAL_CIRCLE_DISPLAY_NAME,
            &system_owner,
        )?;
        Ok(mgr)
    }

    /// Create a manager with an explicit local sovereign seed (useful for deterministic tests).
    pub fn with_seed(local_seed: [u8; 32]) -> Self {
        Self::try_with_seed(local_seed).expect("failed to initialize built-in personal circle")
    }

    /// Create a new sovereign circle with an isolated root key, non-overlapping `100.64.<slot>.0/24`
    /// subnet, independent `<slug>.flx` MagicDNS suffix, `HardIsolated` policy, and `Disabled` VPN share.
    pub fn create_circle(
        &mut self,
        circle_id: &str,
        display_name: &str,
        owner_actor: &Actor,
    ) -> Result<CircleView, CircleError> {
        require_human(owner_actor, "create_circle")?;
        let slug = parse_circle_id(circle_id)?;
        let clean_name = sanitize_display_name(display_name)?;
        if self.circles.contains_key(&slug) {
            return Err(CircleError::CircleAlreadyExists(slug));
        }
        if self.circles.len() >= MAX_CIRCLES {
            return Err(CircleError::CircleLimitReached);
        }
        let mut used_slots = BTreeSet::new();
        for &s in self.slot_to_circle.keys() {
            used_slots.insert(s);
        }
        let slot =
            allocate_circle_subnet_slot(&slug, &used_slots).ok_or(CircleError::SubnetExhausted)?;
        let salt = generate_entropy_32()?;
        let root_key = CircleRootKey::derive(self.local_seed.as_bytes(), &slug, &salt);
        let root_key_id = root_key.root_key_id(&slug);
        let pair_code_id = root_key.pair_code_id(&slug);
        let state = CircleState {
            circle_id: slug.clone(),
            display_name: clean_name,
            owner_actor: owner_actor.actor_id(),
            enabled: true,
            root_key,
            root_key_id,
            pair_code_id,
            subnet_slot: slot,
            dns_suffix: circle_dns_suffix(&slug),
            isolation_policy: IsolationPolicy::HardIsolated,
            vpn_share_policy: VpnSharePolicy::Disabled,
            peers: VecMap::new(),
        };
        let view = state.to_view();
        self.slot_to_circle.insert(slot, slug.clone());
        self.circles.insert(slug, state);
        Ok(view)
    }

    /// Add or re-activate a peer inside `circle_id` (a peer may belong to multiple circles).
    pub fn add_peer(
        &mut self,
        circle_id: &str,
        peer_id: &str,
        device_name: &str,
        owner_actor: &Actor,
    ) -> Result<CirclePeer, CircleError> {
        require_human(owner_actor, "add_peer")?;
        let slug = parse_circle_id(circle_id)?;
        if !is_valid_peer_id(peer_id) {
            return Err(CircleError::InvalidPeerId(sanitize_err_snippet(peer_id)));
        }
        let circle = self
            .circles
            .get_mut(&slug)
            .ok_or_else(|| CircleError::CircleNotFound(slug.clone()))?;
        let (device_slug, fqdn) = build_circle_peer_fqdn(device_name, &slug)
            .map_err(|e| CircleError::InvalidDeviceName(sanitize_err_snippet(device_name), e))?;
        if let Some(conflict) = circle
            .peers
            .values()
            .find(|p| p.device_slug == device_slug && p.peer_id != peer_id)
        {
            return Err(CircleError::DeviceSlugConflict {
                circle_id: circle_id.to_string(),
                slug: device_slug,
                owner_peer_id: conflict.peer_id.clone(),
            });
        }
        if let Some(existing) = circle.peers.get_mut(peer_id) {
            existing.device_slug = device_slug;
            existing.fqdn = fqdn;
            existing.online = true;
            return Ok(existing.clone());
        }
        if circle.peers.len() >= MAX_PEERS_PER_CIRCLE {
            return Err(CircleError::PeerLimitReached(circle_id.to_string()));
        }
        let mut used_ips = BTreeSet::new();
        for p in circle.peers.values() {
            used_ips.insert(p.virtual_ip);
        }
        let virtual_ip = derive_circle_peer_ip(circle_id, circle.subnet_slot, peer_id, &used_ips)
            .ok_or_else(|| CircleError::PeerLimitReached(circle_id.to_string()))?;
        let peer = CirclePeer {
            peer_id: peer_id.to_string(),
            device_slug,
            fqdn,
            virtual_ip,
            online: true,
        };
        circle.peers.insert(peer_id.to_string(), peer.clone());
        Ok(peer)
    }

    /// Disconnect or reconnect a single circle without affecting any other circle.
    pub fn toggle_circle(
        &mut self,
        circle_id: &str,
        enabled: bool,
        actor: &Actor,
    ) -> Result<CircleView, CircleError> {
        require_human(actor, "toggle_circle")?;
        let slug = parse_circle_id(circle_id)?;
        let circle = self
            .circles
            .get_mut(&slug)
            .ok_or(CircleError::CircleNotFound(slug))?;
        circle.enabled = enabled;
        Ok(circle.to_view())
    }

    /// Configure per-circle VPN sharing policy (`Disabled`, `ExitOnly`, or `FullSubSync`).
    pub fn set_vpn_share_policy(
        &mut self,
        circle_id: &str,
        policy: VpnSharePolicy,
        actor: &Actor,
    ) -> Result<CircleView, CircleError> {
        require_human(actor, "set_vpn_share_policy")?;
        let slug = parse_circle_id(circle_id)?;
        if let Some(gid) = policy.target_group_id()
            && !is_valid_identifier_slug(gid)
        {
            return Err(CircleError::InvalidTargetGroupId(sanitize_err_snippet(gid)));
        }
        let circle = self
            .circles
            .get_mut(&slug)
            .ok_or(CircleError::CircleNotFound(slug))?;
        circle.vpn_share_policy = policy;
        Ok(circle.to_view())
    }

    /// Explicitly approve a narrow directional 5-tuple cross-circle bridge rule.
    pub fn add_bridge_rule(
        &mut self,
        rule: BridgeRule,
        actor: &Actor,
    ) -> Result<BridgeRule, CircleError> {
        require_human(actor, "add_bridge_rule")?;
        let src_slug = parse_circle_id(&rule.src_circle)?;
        let dst_slug = parse_circle_id(&rule.dst_circle)?;
        if src_slug == dst_slug {
            return Err(CircleError::InvalidBridgeRule(
                "src_circle and dst_circle must differ".to_string(),
            ));
        }
        if !self.circles.contains_key(&src_slug) {
            return Err(CircleError::CircleNotFound(src_slug));
        }
        if !self.circles.contains_key(&dst_slug) {
            return Err(CircleError::CircleNotFound(dst_slug));
        }
        if !is_valid_peer_id(&rule.src_peer) || !is_valid_peer_id(&rule.dst_peer) {
            return Err(CircleError::InvalidBridgeRule(
                "src_peer and dst_peer must be valid peer identifiers".to_string(),
            ));
        }
        if rule.dst_port == 0 {
            return Err(CircleError::InvalidBridgeRule(
                "dst_port must be 1..=65535".to_string(),
            ));
        }
        if !self.bridges.contains(&rule) {
            if self.bridges.len() >= MAX_BRIDGE_RULES {
                return Err(CircleError::BridgeLimitReached);
            }
            self.bridges.push(rule.clone());
            flx_core::compact_sort(&mut self.bridges);
        }
        Ok(rule)
    }

    /// List redacted views of all circles (ordered deterministically by `circle_id`).
    pub fn list_circles(&self) -> Vec<CircleView> {
        self.circles.values().map(CircleState::to_view).collect()
    }

    /// Fetch a single redacted circle view.
    pub fn get_circle(&self, circle_id: &str) -> Option<CircleView> {
        self.circles.get(circle_id).map(CircleState::to_view)
    }

    /// List all explicitly approved cross-circle bridge rules.
    pub fn list_bridges(&self) -> Vec<BridgeRule> {
        self.bridges.clone()
    }

    /// Return ONLY peers belonging to `circle_id` (zero cross-circle peer visibility).
    pub fn visible_peers_for(&self, circle_id: &str) -> Vec<CirclePeer> {
        self.circles
            .get(circle_id)
            .filter(|c| c.enabled)
            .map(|c| c.peers.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Authenticate a wire payload strictly within `circle_id`'s cryptographic domain.
    pub fn authenticate_circle_frame(
        &self,
        circle_id: &str,
        payload: &[u8],
    ) -> Result<[u8; 32], CircleError> {
        let slug = parse_circle_id(circle_id)?;
        let circle = self
            .circles
            .get(&slug)
            .ok_or_else(|| CircleError::CircleNotFound(slug.clone()))?;
        if !circle.enabled {
            return Err(CircleError::CircleDisabled(slug));
        }
        Ok(circle.root_key.authenticate_frame(&slug, payload))
    }

    /// Verify a wire payload MAC strictly within `circle_id`'s cryptographic domain.
    pub fn verify_circle_frame(&self, circle_id: &str, payload: &[u8], mac: &[u8; 32]) -> bool {
        self.circles
            .get(circle_id)
            .filter(|c| c.enabled)
            .is_some_and(|c| c.root_key.verify_frame(circle_id, payload, mac))
    }
}

pub(super) fn require_human(actor: &Actor, op: &'static str) -> Result<(), CircleError> {
    if actor.is_human() {
        Ok(())
    } else {
        Err(CircleError::HumanActorRequired(op))
    }
}

pub(super) fn parse_circle_id(raw: &str) -> Result<String, CircleError> {
    validate_circle_slug(raw)
        .map_err(|msg| CircleError::InvalidCircleId(sanitize_err_snippet(raw), msg.to_string()))
}

pub(super) fn sanitize_err_snippet(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(32).collect()
}

fn sanitize_display_name(raw: &str) -> Result<String, CircleError> {
    if raw.chars().any(char::is_control) {
        return Err(CircleError::InvalidDisplayName(
            "display_name must not contain control characters".to_string(),
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_CIRCLE_DISPLAY_NAME_LEN {
        return Err(CircleError::InvalidDisplayName(format!(
            "display_name must be 1..={MAX_CIRCLE_DISPLAY_NAME_LEN} bytes"
        )));
    }
    Ok(trimmed.to_string())
}
