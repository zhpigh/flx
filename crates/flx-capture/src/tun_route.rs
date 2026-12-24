//! Anti-loop macOS `utun` dry-run route table planner (0 `unsafe`, NEVER mutates host routing).
//!
//! Excludes proxy server exit IPs, loopback, RFC1918 LAN, link-local, CGNAT/Mesh,
//! multicast/broadcast, IPv6 ULA, and control-plane endpoints from TUN capture, while
//! emitting verifiable split-default takeover routes and rollback commands.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use flx_core::routing::trie::IpCidr;
use serde::{Deserialize, Serialize};

use crate::tun_udp::TunLoopGuard;

/// Explicit reason a destination CIDR/IP bypasses TUN capture (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteBypassReason {
    ProxyServerEgress,
    Loopback,
    PrivateLan,
    LinkLocal,
    CgnatMesh,
    ControlPlane,
    MulticastOrBroadcast,
    Custom,
}

/// Single planned route table entry (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunRouteEntry {
    pub destination_cidr: String,
    pub via: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bypass_reason: Option<RouteBypassReason>,
    pub is_ipv6: bool,
}

/// Pure input parameters for computing a verifiable dry-run macOS `utun` route plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunRoutePlannerInput {
    pub tun_interface: String,
    pub tun_ipv4: Ipv4Addr,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tun_ipv6: Option<Ipv6Addr>,
    pub fake_ip_cidr: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_egress_iface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_gateway_v4: Option<Ipv4Addr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_gateway_v6: Option<Ipv6Addr>,
    #[serde(default)]
    pub proxy_server_ips: Vec<IpAddr>,
    #[serde(default)]
    pub control_plane_ips: Vec<IpAddr>,
    #[serde(default)]
    pub extra_bypass_cidrs: Vec<String>,
}

impl Default for TunRoutePlannerInput {
    fn default() -> Self {
        Self {
            tun_interface: "utun9".to_string(),
            tun_ipv4: Ipv4Addr::new(198, 18, 0, 1),
            tun_ipv6: Some(Ipv6Addr::new(0xfd18, 0x0198, 0, 0, 0, 0, 0, 1)),
            fake_ip_cidr: "198.18.0.0/16".to_string(),
            primary_egress_iface: Some("en0".to_string()),
            default_gateway_v4: Some(Ipv4Addr::new(192, 168, 1, 1)),
            default_gateway_v6: None,
            proxy_server_ips: Vec::new(),
            control_plane_ips: Vec::new(),
            extra_bypass_cidrs: Vec::new(),
        }
    }
}

/// Verifiable, dry-run macOS `utun` anti-loop routing plan (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunRoutePlan {
    pub plan_version: u64,
    pub platform: String,
    pub tun_interface: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_egress_iface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_gateway_v4: Option<Ipv4Addr>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_gateway_v6: Option<Ipv6Addr>,
    pub dry_run: bool,
    pub takeover_routes: Vec<TunRouteEntry>,
    pub bypass_routes: Vec<TunRouteEntry>,
    pub dry_run_commands: Vec<Vec<String>>,
    pub rollback_commands: Vec<Vec<String>>,
}

fn sanitize_iface_name(raw: Option<&str>, fallback: &str) -> String {
    let Some(s) = raw.map(str::trim) else {
        return fallback.to_string();
    };
    let valid = !s.is_empty()
        && s.len() <= 16
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if valid {
        s.to_string()
    } else {
        fallback.to_string()
    }
}

fn sanitize_cidr(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    if !trimmed.starts_with('-') && IpCidr::parse(trimmed).is_some() {
        trimmed.to_string()
    } else {
        fallback.to_string()
    }
}

/// Build a deterministic, verifiable dry-run macOS `utun` route plan without invoking OS binaries.
pub fn build_macos_utun_route_plan(
    input: &TunRoutePlannerInput,
    plan_version: u64,
) -> TunRoutePlan {
    let tun_if = sanitize_iface_name(Some(&input.tun_interface), "utun9");
    let egress_iface = sanitize_iface_name(input.primary_egress_iface.as_deref(), "en0");
    let fake_ip_cidr = sanitize_cidr(&input.fake_ip_cidr, "198.18.0.0/16");
    let via_v4 = input
        .default_gateway_v4
        .map(|gw| gw.to_string())
        .unwrap_or_else(|| egress_iface.clone());
    let via_v6 = input
        .default_gateway_v6
        .map(|gw| gw.to_string())
        .unwrap_or_else(|| egress_iface.clone());

    let mut takeover_routes = vec![
        TunRouteEntry {
            destination_cidr: fake_ip_cidr,
            via: tun_if.clone(),
            bypass_reason: None,
            is_ipv6: false,
        },
        TunRouteEntry {
            destination_cidr: "0.0.0.0/1".to_string(),
            via: tun_if.clone(),
            bypass_reason: None,
            is_ipv6: false,
        },
        TunRouteEntry {
            destination_cidr: "128.0.0.0/1".to_string(),
            via: tun_if.clone(),
            bypass_reason: None,
            is_ipv6: false,
        },
    ];
    if input.tun_ipv6.is_some() {
        takeover_routes.push(TunRouteEntry {
            destination_cidr: "::/1".to_string(),
            via: tun_if.clone(),
            bypass_reason: None,
            is_ipv6: true,
        });
        takeover_routes.push(TunRouteEntry {
            destination_cidr: "8000::/1".to_string(),
            via: tun_if.clone(),
            bypass_reason: None,
            is_ipv6: true,
        });
    }

    let mut seen = BTreeSet::new();
    let mut bypass_routes = Vec::new();
    let mut push_bypass = |cidr: String, reason: RouteBypassReason, is_ipv6: bool| {
        if IpCidr::parse(&cidr).is_none() || !seen.insert(cidr.clone()) {
            return;
        }
        let via = if is_ipv6 {
            via_v6.clone()
        } else {
            via_v4.clone()
        };
        bypass_routes.push(TunRouteEntry {
            destination_cidr: cidr,
            via,
            bypass_reason: Some(reason),
            is_ipv6,
        });
    };

    // 1. Mandatory anti-loop system/LAN/private/control CIDRs (IPv4 & IPv6)
    let builtins: &[(&str, RouteBypassReason, bool)] = &[
        ("127.0.0.0/8", RouteBypassReason::Loopback, false),
        ("::1/128", RouteBypassReason::Loopback, true),
        ("10.0.0.0/8", RouteBypassReason::PrivateLan, false),
        ("172.16.0.0/12", RouteBypassReason::PrivateLan, false),
        ("192.168.0.0/16", RouteBypassReason::PrivateLan, false),
        ("fc00::/7", RouteBypassReason::PrivateLan, true),
        ("169.254.0.0/16", RouteBypassReason::LinkLocal, false),
        ("fe80::/10", RouteBypassReason::LinkLocal, true),
        ("100.64.0.0/10", RouteBypassReason::CgnatMesh, false),
        (
            "224.0.0.0/4",
            RouteBypassReason::MulticastOrBroadcast,
            false,
        ),
        (
            "255.255.255.255/32",
            RouteBypassReason::MulticastOrBroadcast,
            false,
        ),
        ("ff00::/8", RouteBypassReason::MulticastOrBroadcast, true),
    ];
    for &(cidr, reason, is_v6) in builtins {
        push_bypass(cidr.to_string(), reason, is_v6);
    }

    // 2. Proxy server egress host routes (/32 or /128) — defeats TUN encapsulation loops
    for &ip in &input.proxy_server_ips {
        match ip {
            IpAddr::V4(v4) => push_bypass(
                format!("{v4}/32"),
                RouteBypassReason::ProxyServerEgress,
                false,
            ),
            IpAddr::V6(v6) => push_bypass(
                format!("{v6}/128"),
                RouteBypassReason::ProxyServerEgress,
                true,
            ),
        }
    }

    // 3. Control-plane / pinned endpoints host routes
    for &ip in &input.control_plane_ips {
        match ip {
            IpAddr::V4(v4) => {
                push_bypass(format!("{v4}/32"), RouteBypassReason::ControlPlane, false)
            }
            IpAddr::V6(v6) => {
                push_bypass(format!("{v6}/128"), RouteBypassReason::ControlPlane, true)
            }
        }
    }

    // 4. Extra operator-configured bypass CIDRs
    for raw in &input.extra_bypass_cidrs {
        let trimmed = raw.trim();
        let is_v6 = trimmed.contains(':');
        push_bypass(trimmed.to_string(), RouteBypassReason::Custom, is_v6);
    }

    let (dry_run_commands, rollback_commands) =
        build_macos_route_cmds(&tun_if, input, &takeover_routes, &bypass_routes);

    TunRoutePlan {
        plan_version,
        platform: "macos".to_string(),
        tun_interface: tun_if,
        primary_egress_iface: input
            .primary_egress_iface
            .as_deref()
            .map(|s| sanitize_iface_name(Some(s), "en0")),
        default_gateway_v4: input.default_gateway_v4,
        default_gateway_v6: input.default_gateway_v6,
        dry_run: true,
        takeover_routes,
        bypass_routes,
        dry_run_commands,
        rollback_commands,
    }
}

fn build_macos_route_cmds(
    tun_if: &str,
    input: &TunRoutePlannerInput,
    takeover: &[TunRouteEntry],
    bypass: &[TunRouteEntry],
) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let mut apply = Vec::new();
    let mut rollback = Vec::new();

    apply.push(vec![
        "/sbin/ifconfig".into(),
        tun_if.into(),
        "inet".into(),
        input.tun_ipv4.to_string(),
        input.tun_ipv4.to_string(),
        "up".into(),
    ]);
    if let Some(v6) = input.tun_ipv6 {
        apply.push(vec![
            "/sbin/ifconfig".into(),
            tun_if.into(),
            "inet6".into(),
            format!("{v6}/64"),
            "up".into(),
        ]);
    }
    for entry in bypass {
        if matches!(
            entry.bypass_reason,
            Some(
                RouteBypassReason::ProxyServerEgress
                    | RouteBypassReason::ControlPlane
                    | RouteBypassReason::CgnatMesh
                    | RouteBypassReason::PrivateLan
                    | RouteBypassReason::Custom
            )
        ) {
            let mut add_cmd = vec!["/sbin/route".into(), "-n".into(), "add".into()];
            let mut del_cmd = vec!["/sbin/route".into(), "-n".into(), "delete".into()];
            if entry.is_ipv6 {
                add_cmd.push("-inet6".into());
                del_cmd.push("-inet6".into());
            }
            add_cmd.push("-net".into());
            add_cmd.push(entry.destination_cidr.clone());
            if entry.via.parse::<IpAddr>().is_err() {
                add_cmd.push("-interface".into());
            }
            add_cmd.push(entry.via.clone());
            del_cmd.push("-net".into());
            del_cmd.push(entry.destination_cidr.clone());
            apply.push(add_cmd);
            rollback.push(del_cmd);
        }
    }
    for entry in takeover {
        let mut add_cmd = vec!["/sbin/route".into(), "-n".into(), "add".into()];
        let mut del_cmd = vec!["/sbin/route".into(), "-n".into(), "delete".into()];
        if entry.is_ipv6 {
            add_cmd.push("-inet6".into());
            del_cmd.push("-inet6".into());
        }
        add_cmd.push("-net".into());
        add_cmd.push(entry.destination_cidr.clone());
        add_cmd.push("-interface".into());
        add_cmd.push(entry.via.clone());
        del_cmd.push("-net".into());
        del_cmd.push(entry.destination_cidr.clone());
        apply.push(add_cmd);
        rollback.push(del_cmd);
    }
    (apply, rollback)
}

impl TunRoutePlan {
    /// Returns the bypass reason if `ip` is excluded from TUN takeover by this plan.
    pub fn is_ip_bypassed(&self, ip: IpAddr) -> Option<RouteBypassReason> {
        for entry in &self.bypass_routes {
            if let Some(cidr) = IpCidr::parse(&entry.destination_cidr)
                && cidr.contains(ip)
            {
                return entry.bypass_reason;
            }
        }
        None
    }

    /// Verify that loopback, RFC1918 LAN, link-local, and every `required_proxy_ip` are bypassed
    /// so TUN takeover cannot form an encapsulation loop or self-lockout.
    pub fn verify_no_loop(&self, required_proxy_ips: &[IpAddr]) -> Result<(), String> {
        let mandatory: [IpAddr; 6] = [
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(Ipv6Addr::LOCALHOST),
            IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
            IpAddr::V4(Ipv4Addr::new(169, 254, 1, 1)),
        ];
        for ip in mandatory {
            if self.is_ip_bypassed(ip).is_none() {
                return Err(format!("mandatory anti-loop IP {ip} is not bypassed"));
            }
        }
        for &ip in required_proxy_ips {
            if self.is_ip_bypassed(ip).is_none() {
                return Err(format!("proxy server egress IP {ip} is not bypassed"));
            }
        }
        Ok(())
    }

    /// Synchronize a runtime `TunLoopGuard` with the proxy & control-plane IPs in `input`.
    pub fn sync_loop_guard(input: &TunRoutePlannerInput, guard: &mut TunLoopGuard) {
        guard.clear_protected_ips();
        for &ip in &input.proxy_server_ips {
            guard.protect_ip(ip);
        }
        for &ip in &input.control_plane_ips {
            guard.protect_ip(ip);
        }
    }
}
