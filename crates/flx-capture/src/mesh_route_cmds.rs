//! Platform-specific split-subnet route installation/rollback commands and
//! Windows/Linux/macOS ICMP firewall + SNAT helpers for `mesh_route` (0 `unsafe`).

use std::net::Ipv4Addr;

use crate::mesh_route::{MESH_CGNAT_CIDR, MeshFirewallRuleSpec, MeshRouteOs, MeshRoutePlanEntry};

pub(crate) fn build_platform_route_commands(
    os: MeshRouteOs,
    tun_if: &str,
    local_ip: Ipv4Addr,
    routes: &[MeshRoutePlanEntry],
) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let mut apply = Vec::with_capacity(routes.len() + 1);
    let mut rollback = Vec::with_capacity(routes.len());
    match os {
        MeshRouteOs::MacOs => {
            apply.push(vec![
                "/sbin/ifconfig".into(),
                tun_if.into(),
                "inet".into(),
                local_ip.to_string(),
                local_ip.to_string(),
                "up".into(),
            ]);
            for r in routes {
                let is_v6 = r.destination_cidr.contains(':');
                let mut add = vec!["/sbin/route".into(), "-n".into(), "add".into()];
                let mut del = vec!["/sbin/route".into(), "-n".into(), "delete".into()];
                if is_v6 {
                    add.push("-inet6".into());
                    del.push("-inet6".into());
                }
                add.extend([
                    "-net".into(),
                    r.destination_cidr.clone(),
                    "-interface".into(),
                    tun_if.into(),
                ]);
                del.extend(["-net".into(), r.destination_cidr.clone()]);
                apply.push(add);
                rollback.push(del);
            }
        }
        MeshRouteOs::Linux => {
            for r in routes {
                apply.push(vec![
                    "ip".into(),
                    "route".into(),
                    "replace".into(),
                    r.destination_cidr.clone(),
                    "dev".into(),
                    tun_if.into(),
                    "metric".into(),
                    r.metric.to_string(),
                ]);
                rollback.push(vec![
                    "ip".into(),
                    "route".into(),
                    "del".into(),
                    r.destination_cidr.clone(),
                    "dev".into(),
                    tun_if.into(),
                ]);
            }
        }
        MeshRouteOs::Windows => {
            for r in routes {
                apply.push(vec![
                    "netsh".into(),
                    "interface".into(),
                    "ipv4".into(),
                    "add".into(),
                    "route".into(),
                    r.destination_cidr.clone(),
                    tun_if.into(),
                    format!("metric={}", r.metric),
                    "store=active".into(),
                ]);
                rollback.push(vec![
                    "netsh".into(),
                    "interface".into(),
                    "ipv4".into(),
                    "delete".into(),
                    "route".into(),
                    r.destination_cidr.clone(),
                    tun_if.into(),
                    "store=active".into(),
                ]);
            }
        }
    }
    rollback.reverse();
    (apply, rollback)
}

/// Generate OS-specific firewall & SNAT commands scoped strictly to the `flx` TUN interface
/// so Windows/Linux peers never silently drop incoming mesh ICMP echo requests or replies.
pub fn build_mesh_firewall_spec(
    os: MeshRouteOs,
    tun_if: &str,
    routes: &[MeshRoutePlanEntry],
    enable_snat: bool,
    egress_lan_iface: Option<&str>,
) -> MeshFirewallRuleSpec {
    let rule_name = format!("flx-mesh-icmp-{tun_if}");
    let mut apply = Vec::new();
    let mut rollback = Vec::new();
    match os {
        MeshRouteOs::Windows => {
            let remote_cidrs: Vec<String> = routes
                .iter()
                .filter(|r| !r.destination_cidr.contains(':'))
                .map(|r| r.destination_cidr.clone())
                .collect();
            let remote_arg = format!("remoteip={}", remote_cidrs.join(","));
            apply.push(vec![
                "netsh".into(),
                "advfirewall".into(),
                "firewall".into(),
                "add".into(),
                "rule".into(),
                format!("name={rule_name}"),
                "dir=in".into(),
                "action=allow".into(),
                "protocol=icmpv4:8,any".into(),
                format!("localip={MESH_CGNAT_CIDR}"),
                remote_arg,
            ]);
            rollback.push(vec![
                "netsh".into(),
                "advfirewall".into(),
                "firewall".into(),
                "delete".into(),
                "rule".into(),
                format!("name={rule_name}"),
            ]);
        }
        MeshRouteOs::Linux => {
            let icmp_args = |op: &str| {
                vec![
                    "iptables".into(),
                    op.into(),
                    "INPUT".into(),
                    "-i".into(),
                    tun_if.into(),
                    "-p".into(),
                    "icmp".into(),
                    "--icmp-type".into(),
                    "echo-request".into(),
                    "-j".into(),
                    "ACCEPT".into(),
                ]
            };
            apply.push(icmp_args("-I"));
            rollback.push(icmp_args("-D"));
            if enable_snat && let Some(egress) = egress_lan_iface {
                let fwd_out = |op: &str| {
                    vec![
                        "iptables".into(),
                        op.into(),
                        "FORWARD".into(),
                        "-i".into(),
                        tun_if.into(),
                        "-o".into(),
                        egress.into(),
                        "-j".into(),
                        "ACCEPT".into(),
                    ]
                };
                let fwd_in = |op: &str| {
                    vec![
                        "iptables".into(),
                        op.into(),
                        "FORWARD".into(),
                        "-i".into(),
                        egress.into(),
                        "-o".into(),
                        tun_if.into(),
                        "-m".into(),
                        "conntrack".into(),
                        "--ctstate".into(),
                        "RELATED,ESTABLISHED".into(),
                        "-j".into(),
                        "ACCEPT".into(),
                    ]
                };
                let masq = |op: &str| {
                    vec![
                        "iptables".into(),
                        "-t".into(),
                        "nat".into(),
                        op.into(),
                        "POSTROUTING".into(),
                        "-s".into(),
                        MESH_CGNAT_CIDR.into(),
                        "-o".into(),
                        egress.into(),
                        "-j".into(),
                        "MASQUERADE".into(),
                    ]
                };
                apply.extend([fwd_out("-I"), fwd_in("-I"), masq("-A")]);
                rollback.extend([masq("-D"), fwd_in("-D"), fwd_out("-D")]);
            }
        }
        MeshRouteOs::MacOs => {}
    }
    MeshFirewallRuleSpec {
        os,
        rule_name,
        interface_scoped: true,
        snat_enabled: enable_snat && os == MeshRouteOs::Linux && egress_lan_iface.is_some(),
        apply_commands: apply,
        rollback_commands: rollback,
    }
}
