//! Cross-subnet Mesh split-route planner, Clash/Fake-IP coexistence verifier, and
//! Windows/Linux/macOS ICMP firewall + SNAT helpers (0 `unsafe`, NEVER mutates host routes).

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, Ipv6Addr};

use flx_core::routing::trie::IpCidr;
use serde::{Deserialize, Serialize};

pub use crate::mesh_route_cmds::build_mesh_firewall_spec;
use crate::mesh_route_cmds::build_platform_route_commands;
use crate::tun_icmp::is_cgnat_mesh_v4;

/// Default anti-lockout rollback window (seconds) for split-subnet route installation.
pub const DEFAULT_MESH_ROUTE_ROLLBACK_SECS: u64 = 10;
/// RFC 6598 CGNAT Mesh virtual overlay CIDR.
pub const MESH_CGNAT_CIDR: &str = "100.64.0.0/10";
/// Standard host proxy / Clash Fake-IP CIDR that Mesh routes MUST never overlap.
pub const DEFAULT_FAKE_IP_CIDR: &str = "198.18.0.0/15";

/// Target OS for cross-subnet Mesh route & firewall rule generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshRouteOs {
    MacOs,
    Linux,
    Windows,
}

impl MeshRouteOs {
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "macos" | "darwin" => Some(Self::MacOs),
            "linux" | "android" => Some(Self::Linux),
            "windows" | "win" | "win32" => Some(Self::Windows),
            _ => None,
        }
    }
}

/// Pure input parameters for computing a coexistence-safe cross-subnet Mesh route plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshRoutePlanInput {
    pub os: MeshRouteOs,
    pub tun_interface: String,
    pub local_mesh_ipv4: Ipv4Addr,
    #[serde(default)]
    pub local_lan_cidrs: Vec<String>,
    #[serde(default)]
    pub approved_remote_subnets: Vec<String>,
    #[serde(default = "default_fake_ip_cidr")]
    pub clash_fake_ip_cidr: String,
    #[serde(default)]
    pub enable_subnet_router_snat: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub egress_lan_iface: Option<String>,
    #[serde(default = "default_rollback_secs")]
    pub rollback_deadline_secs: u64,
}

fn default_fake_ip_cidr() -> String {
    DEFAULT_FAKE_IP_CIDR.to_string()
}

const fn default_rollback_secs() -> u64 {
    DEFAULT_MESH_ROUTE_ROLLBACK_SECS
}

impl Default for MeshRoutePlanInput {
    fn default() -> Self {
        Self {
            os: MeshRouteOs::current(),
            tun_interface: if cfg!(target_os = "macos") {
                "utun10".to_string()
            } else {
                "flx0".to_string()
            },
            local_mesh_ipv4: Ipv4Addr::new(100, 64, 1, 1),
            local_lan_cidrs: Vec::new(),
            approved_remote_subnets: Vec::new(),
            clash_fake_ip_cidr: DEFAULT_FAKE_IP_CIDR.to_string(),
            enable_subnet_router_snat: false,
            egress_lan_iface: None,
            rollback_deadline_secs: DEFAULT_MESH_ROUTE_ROLLBACK_SECS,
        }
    }
}

/// Single split-subnet route bound strictly to the `flx` Mesh TUN interface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeshRoutePlanEntry {
    pub destination_cidr: String,
    pub via_interface: String,
    pub metric: u16,
    pub is_mesh_cgnat: bool,
}

/// Platform-scoped ICMP/SNAT firewall specification with symmetric rollback commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeshFirewallRuleSpec {
    pub os: MeshRouteOs,
    pub rule_name: String,
    pub interface_scoped: bool,
    pub snat_enabled: bool,
    pub apply_commands: Vec<Vec<String>>,
    pub rollback_commands: Vec<Vec<String>>,
}

/// Rejected/skipped subnet advertisement with explicit coexistence or safety reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RejectedMeshSubnet {
    pub cidr: String,
    pub reason: String,
}

/// Verifiable, dry-run split-subnet Mesh route & firewall plan guaranteeing coexistence with
/// host proxy / Clash Fake-IP (`198.18.0.0/15`) and zero host default-route hijack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeshRoutePlan {
    pub os: MeshRouteOs,
    pub tun_interface: String,
    pub local_mesh_ipv4: Ipv4Addr,
    pub clash_fake_ip_cidr: String,
    pub rollback_deadline_secs: u64,
    pub dry_run: bool,
    pub routes: Vec<MeshRoutePlanEntry>,
    pub rejected_subnets: Vec<RejectedMeshSubnet>,
    pub apply_commands: Vec<Vec<String>>,
    pub rollback_commands: Vec<Vec<String>>,
    pub firewall: MeshFirewallRuleSpec,
}

fn sanitize_iface(raw: &str, fallback: &str) -> String {
    let s = raw.trim();
    let ok = !s.is_empty()
        && s.len() <= 24
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if ok {
        s.to_string()
    } else {
        fallback.to_string()
    }
}

fn cidrs_overlap(a: IpCidr, b: IpCidr) -> bool {
    a.subsumes(&b) || b.subsumes(&a)
}

fn format_canonical_cidr(cidr: IpCidr) -> String {
    match cidr {
        IpCidr::V4 {
            network, prefix, ..
        } => format!("{}/{prefix}", Ipv4Addr::from(network)),
        IpCidr::V6 {
            network, prefix, ..
        } => format!("{}/{prefix}", Ipv6Addr::from(network)),
    }
}

const fn is_default_or_split_default(cidr: IpCidr) -> bool {
    match cidr {
        IpCidr::V4 { prefix, .. } | IpCidr::V6 { prefix, .. } => prefix <= 1,
    }
}

/// Build a deterministic, coexistence-verified split-subnet Mesh route & firewall plan.
pub fn build_mesh_route_plan(input: &MeshRoutePlanInput) -> MeshRoutePlan {
    let default_if = match input.os {
        MeshRouteOs::MacOs => "utun10",
        MeshRouteOs::Linux => "flx0",
        MeshRouteOs::Windows => "flx-mesh",
    };
    let tun_if = sanitize_iface(&input.tun_interface, default_if);
    let local_ip = if is_cgnat_mesh_v4(input.local_mesh_ipv4) {
        input.local_mesh_ipv4
    } else {
        Ipv4Addr::new(100, 64, 1, 1)
    };
    let fake_ip_cidr_str = IpCidr::parse(input.clash_fake_ip_cidr.trim())
        .map(format_canonical_cidr)
        .unwrap_or_else(|| DEFAULT_FAKE_IP_CIDR.to_string());
    let fake_ip_cidr = IpCidr::parse(&fake_ip_cidr_str).expect("canonical Fake-IP CIDR must parse");
    let cgnat_cidr = IpCidr::parse(MESH_CGNAT_CIDR).expect("CGNAT CIDR must parse");
    let local_lans: Vec<IpCidr> = input
        .local_lan_cidrs
        .iter()
        .filter_map(|s| IpCidr::parse(s.trim()))
        .collect();
    let forbidden: Vec<IpCidr> = [
        "0.0.0.0/8",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "224.0.0.0/4",
        "::1/128",
        "fe80::/10",
        "ff00::/8",
    ]
    .iter()
    .filter_map(|s| IpCidr::parse(s))
    .collect();

    let mut routes = vec![MeshRoutePlanEntry {
        destination_cidr: MESH_CGNAT_CIDR.to_string(),
        via_interface: tun_if.clone(),
        metric: 5,
        is_mesh_cgnat: true,
    }];
    let mut seen = BTreeSet::new();
    seen.insert(MESH_CGNAT_CIDR.to_string());
    let mut rejected = Vec::new();

    for raw in &input.approved_remote_subnets {
        let trimmed = raw.trim();
        let Some(parsed) = IpCidr::parse(trimmed) else {
            rejected.push(RejectedMeshSubnet {
                cidr: trimmed.to_string(),
                reason: "invalid_cidr".to_string(),
            });
            continue;
        };
        let reject_reason = if is_default_or_split_default(parsed) {
            Some("default_route_hijack_forbidden")
        } else if cidrs_overlap(parsed, fake_ip_cidr) {
            Some("overlaps_clash_fake_ip")
        } else if cidrs_overlap(parsed, cgnat_cidr) {
            Some("covered_by_mesh_cgnat")
        } else if forbidden.iter().any(|f| cidrs_overlap(parsed, *f)) {
            Some("overlaps_reserved_system_cidr")
        } else if local_lans.iter().any(|l| cidrs_overlap(parsed, *l)) {
            Some("overlaps_local_host_lan")
        } else {
            None
        };
        if let Some(reason) = reject_reason {
            rejected.push(RejectedMeshSubnet {
                cidr: trimmed.to_string(),
                reason: reason.to_string(),
            });
            continue;
        }
        let canon = format_canonical_cidr(parsed);
        if seen.insert(canon.clone()) {
            routes.push(MeshRoutePlanEntry {
                destination_cidr: canon,
                via_interface: tun_if.clone(),
                metric: 10,
                is_mesh_cgnat: false,
            });
        }
    }

    let (apply_commands, rollback_commands) =
        build_platform_route_commands(input.os, &tun_if, local_ip, &routes);
    let egress_if = input
        .egress_lan_iface
        .as_deref()
        .map(|s| sanitize_iface(s, "eth0"));
    let firewall = build_mesh_firewall_spec(
        input.os,
        &tun_if,
        &routes,
        input.enable_subnet_router_snat,
        egress_if.as_deref(),
    );

    MeshRoutePlan {
        os: input.os,
        tun_interface: tun_if,
        local_mesh_ipv4: local_ip,
        clash_fake_ip_cidr: fake_ip_cidr_str,
        rollback_deadline_secs: input.rollback_deadline_secs.clamp(1, 60),
        dry_run: true,
        routes,
        rejected_subnets: rejected,
        apply_commands,
        rollback_commands,
        firewall,
    }
}

impl MeshRoutePlan {
    /// Verify coexistence invariants: `100.64.0.0/10` bound to TUN, zero Fake-IP overlap,
    /// zero default-route hijack, and symmetric rollback commands present.
    pub fn verify_coexistence(&self) -> Result<(), String> {
        let fake_ip = IpCidr::parse(&self.clash_fake_ip_cidr)
            .ok_or_else(|| format!("invalid fake_ip cidr '{}'", self.clash_fake_ip_cidr))?;
        if !self
            .routes
            .iter()
            .any(|r| r.destination_cidr == MESH_CGNAT_CIDR && r.via_interface == self.tun_interface)
        {
            return Err("missing 100.64.0.0/10 mesh route on TUN interface".to_string());
        }
        for r in &self.routes {
            let parsed = IpCidr::parse(&r.destination_cidr)
                .ok_or_else(|| format!("invalid route cidr '{}'", r.destination_cidr))?;
            if is_default_or_split_default(parsed) {
                return Err(format!(
                    "route '{}' hijacks host default route",
                    r.destination_cidr
                ));
            }
            if cidrs_overlap(parsed, fake_ip) {
                return Err(format!(
                    "route '{}' collides with Fake-IP '{}'",
                    r.destination_cidr, self.clash_fake_ip_cidr
                ));
            }
        }
        if self.rollback_commands.len() < self.routes.len() {
            return Err("incomplete symmetric rollback commands".to_string());
        }
        Ok(())
    }
}
