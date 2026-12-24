//! Anti-Self-Lockout loopback & witness-based `RuleExpr` evaluation helpers.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::routing::{CompiledExpr, RouteQuery, RuleExpr};
use crate::safety::AntiSelfLockoutPins;

pub(crate) type ExprWitnesses = (Vec<Option<u16>>, Vec<Option<String>>, Vec<Option<String>>);

impl AntiSelfLockoutPins {
    /// Returns `true` if `query` targets `localhost`, `127.0.0.0/8`, or `::1/128` (P1-2).
    pub fn is_loopback_query(&self, query: &RouteQuery) -> bool {
        if let Some(ref domain) = query.domain {
            let norm = domain.trim().trim_matches('.').to_ascii_lowercase();
            if norm == "localhost" || norm.ends_with(".localhost") {
                return true;
            }
            if let Ok(ip) = norm.parse::<IpAddr>()
                && self.cidrs.iter().any(|c| c.contains(ip))
            {
                return true;
            }
        }
        if let Some(ip) = query.ip
            && self.cidrs.iter().any(|c| c.contains(ip))
        {
            return true;
        }
        false
    }

    /// Return the loopback target if `expr` matches `localhost`, `127.0.0.0/8`, or `::1/128`.
    pub fn conflicts_with_loopback(&self, expr: &RuleExpr) -> Option<String> {
        let compiled = CompiledExpr::compile(expr);
        let loopback_v4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
        let loopback_v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
        let witnesses = self.collect_expr_witnesses(expr);
        let mut ips = vec![loopback_v4, loopback_v6];
        self.collect_overlapping_cidr_ips(expr, &mut ips);
        if Self::any_witness_matches(
            &compiled,
            &[RouteQuery::new(Some("localhost".to_string()), None)],
            &witnesses,
        ) {
            return Some("localhost".to_string());
        }
        for ip in ips {
            let bases = [
                RouteQuery::new(None, Some(ip)),
                RouteQuery::new(Some("localhost".to_string()), Some(ip)),
            ];
            if Self::any_witness_matches(&compiled, &bases, &witnesses) {
                return Some(match ip {
                    IpAddr::V4(_) => "127.0.0.0/8".to_string(),
                    IpAddr::V6(_) => "::1/128".to_string(),
                });
            }
        }
        None
    }

    pub(crate) fn collect_expr_witnesses(&self, expr: &RuleExpr) -> ExprWitnesses {
        let mut ports = vec![None];
        let mut paths = vec![None];
        let mut apps = vec![None];
        Self::collect_expr_witnesses_inner(expr, &mut ports, &mut paths, &mut apps);
        (ports, paths, apps)
    }

    fn collect_expr_witnesses_inner(
        expr: &RuleExpr,
        ports: &mut Vec<Option<u16>>,
        paths: &mut Vec<Option<String>>,
        apps: &mut Vec<Option<String>>,
    ) {
        match expr {
            RuleExpr::ApiEndpoint {
                port, path_prefix, ..
            } => {
                if port.is_some() && !ports.contains(port) {
                    ports.push(*port);
                }
                if path_prefix.is_some() && !paths.contains(path_prefix) {
                    paths.push(path_prefix.clone());
                }
            }
            RuleExpr::DstPort(port) => {
                let p = Some(*port);
                if !ports.contains(&p) {
                    ports.push(p);
                }
            }
            RuleExpr::ProcessAndTarget { process, .. } => {
                let p = Some(process.clone());
                if !apps.contains(&p) {
                    apps.push(p);
                }
            }
            RuleExpr::And(items) | RuleExpr::Or(items) => {
                for item in items {
                    Self::collect_expr_witnesses_inner(item, ports, paths, apps);
                }
            }
            RuleExpr::Not(inner) => {
                Self::collect_expr_witnesses_inner(inner, ports, paths, apps);
            }
            _ => {}
        }
    }

    pub(crate) fn any_witness_matches(
        compiled: &CompiledExpr,
        bases: &[RouteQuery],
        witnesses: &ExprWitnesses,
    ) -> bool {
        let (ports, paths, apps) = witnesses;
        for base in bases {
            for port in ports {
                for path in paths {
                    for app in apps {
                        let q = base
                            .clone()
                            .with_endpoint(*port, path.clone())
                            .with_app(app.clone(), Vec::new());
                        if compiled.matches(&q) {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}
