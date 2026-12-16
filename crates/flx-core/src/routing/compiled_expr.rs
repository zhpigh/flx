//! Compiled zero-regex `RuleExpr` evaluator supporting domains, CIDRs, service packs,
//! process trees, API endpoints (`host:port/path`), and `process+target` combinations.

use std::sync::OnceLock;

use crate::routing::RouteQuery;
use crate::routing::RuleExpr;
use crate::routing::endpoint::{host_matches_exact, path_prefix_matches};
use crate::routing::geosite::GeoPackSnapshot;
use crate::routing::process::process_matches;
use crate::routing::service_packs::{compile_service_pack_cidrs, compile_service_pack_trie};
use crate::routing::trie::{DomainSuffixTrie, IpCidr};

fn builtin_geo_pack() -> &'static GeoPackSnapshot {
    static BUILTIN: OnceLock<GeoPackSnapshot> = OnceLock::new();
    BUILTIN.get_or_init(GeoPackSnapshot::builtin)
}

#[derive(Debug, Clone)]
pub(crate) enum CompiledExpr {
    DomainExact(String),
    DomainSuffix(DomainSuffixTrie),
    DomainKeyword(String),
    IpCidr(IpCidr),
    GeoIp(String),
    GeoSite(String),
    DstPort(u16),
    MatchAll,
    ServicePack {
        trie: DomainSuffixTrie,
        cidrs: Vec<IpCidr>,
    },
    AppProcess {
        name_or_bundle: String,
        include_children: bool,
    },
    ApiEndpoint {
        host: String,
        port: Option<u16>,
        path_prefix: Option<String>,
    },
    ProcessAndTarget {
        process: String,
        target_host: String,
        target_trie: DomainSuffixTrie,
    },
    And(Vec<CompiledExpr>),
    Or(Vec<CompiledExpr>),
    Not(Box<CompiledExpr>),
    Never,
}

impl CompiledExpr {
    pub(crate) fn compile(expr: &RuleExpr) -> Self {
        match expr {
            RuleExpr::DomainExact(d) => {
                Self::DomainExact(d.trim().trim_matches('.').to_ascii_lowercase())
            }
            RuleExpr::DomainSuffix(s) => {
                let mut trie = DomainSuffixTrie::default();
                trie.insert(s);
                Self::DomainSuffix(trie)
            }
            RuleExpr::DomainKeyword(k) => Self::DomainKeyword(k.trim().to_ascii_lowercase()),
            RuleExpr::IpCidr(c) => IpCidr::parse(c).map(Self::IpCidr).unwrap_or(Self::Never),
            RuleExpr::GeoIp(tag) => Self::GeoIp(tag.trim().to_ascii_uppercase()),
            RuleExpr::GeoSite(tag) => Self::GeoSite(tag.trim().to_ascii_uppercase()),
            RuleExpr::DstPort(port) => Self::DstPort(*port),
            RuleExpr::MatchAll => Self::MatchAll,
            RuleExpr::ServicePack(id) => compile_service_pack_trie(id)
                .map(|trie| Self::ServicePack {
                    trie,
                    cidrs: compile_service_pack_cidrs(id),
                })
                .unwrap_or(Self::Never),
            RuleExpr::AppProcess {
                name_or_bundle,
                include_children,
            } => Self::AppProcess {
                name_or_bundle: name_or_bundle.trim().to_string(),
                include_children: *include_children,
            },
            RuleExpr::ApiEndpoint {
                host,
                port,
                path_prefix,
            } => Self::ApiEndpoint {
                host: host.trim().trim_matches('.').to_ascii_lowercase(),
                port: *port,
                path_prefix: path_prefix.clone(),
            },
            RuleExpr::ProcessAndTarget {
                process,
                target_host,
            } => {
                let norm_host = target_host.trim().trim_matches('.').to_ascii_lowercase();
                let mut target_trie = DomainSuffixTrie::default();
                if norm_host.parse::<std::net::IpAddr>().is_err() && !norm_host.is_empty() {
                    target_trie.insert(&norm_host);
                }
                Self::ProcessAndTarget {
                    process: process.trim().to_string(),
                    target_host: norm_host,
                    target_trie,
                }
            }
            RuleExpr::And(items) => Self::And(items.iter().map(Self::compile).collect()),
            RuleExpr::Or(items) => Self::Or(items.iter().map(Self::compile).collect()),
            RuleExpr::Not(inner) => Self::Not(Box::new(Self::compile(inner))),
        }
    }

    pub(crate) fn matches(&self, query: &RouteQuery) -> bool {
        self.matches_with_geo(query, None)
    }

    pub(crate) fn matches_with_geo(
        &self,
        query: &RouteQuery,
        geo_pack: Option<&GeoPackSnapshot>,
    ) -> bool {
        match self {
            Self::DomainExact(expected) => query
                .domain
                .as_deref()
                .is_some_and(|d| d.trim().trim_matches('.').eq_ignore_ascii_case(expected)),
            Self::DomainSuffix(trie) => query.domain.as_deref().is_some_and(|d| trie.matches(d)),
            Self::DomainKeyword(kw) => query
                .domain
                .as_deref()
                .is_some_and(|d| !kw.is_empty() && d.to_ascii_lowercase().contains(kw)),
            Self::IpCidr(cidr) => query.ip.is_some_and(|ip| cidr.contains(ip)),
            Self::GeoIp(tag) => {
                let pack = match geo_pack {
                    Some(p) => p,
                    None => builtin_geo_pack(),
                };
                !tag.is_empty()
                    && query
                        .ip
                        .and_then(|ip| pack.lookup_ip(ip))
                        .is_some_and(|found| found.eq_ignore_ascii_case(tag))
            }
            Self::GeoSite(tag) => {
                let pack = match geo_pack {
                    Some(p) => p,
                    None => builtin_geo_pack(),
                };
                !tag.is_empty()
                    && query
                        .domain
                        .as_deref()
                        .and_then(|d| pack.lookup_domain(d))
                        .is_some_and(|found| found.eq_ignore_ascii_case(tag))
            }
            Self::DstPort(port) => query.port == Some(*port),
            Self::MatchAll => true,
            Self::ServicePack { trie, cidrs } => {
                query.domain.as_deref().is_some_and(|d| trie.matches(d))
                    || query
                        .ip
                        .is_some_and(|ip| cidrs.iter().any(|c| c.contains(ip)))
            }
            Self::AppProcess {
                name_or_bundle,
                include_children,
            } => process_matches(
                name_or_bundle,
                *include_children,
                query.app_name.as_deref(),
                &query.app_ancestors,
            ),
            Self::ApiEndpoint {
                host,
                port,
                path_prefix,
            } => {
                if !host_matches_exact(host, query.domain.as_deref(), query.ip) {
                    return false;
                }
                if let Some(expected_port) = port
                    && query.port != Some(*expected_port)
                {
                    return false;
                }
                if let Some(pfx) = path_prefix.as_deref()
                    && !query
                        .path
                        .as_deref()
                        .is_some_and(|qp| path_prefix_matches(pfx, qp))
                {
                    return false;
                }
                true
            }
            Self::ProcessAndTarget {
                process,
                target_host,
                target_trie,
            } => {
                let proc_ok = process_matches(
                    process,
                    true,
                    query.app_name.as_deref(),
                    &query.app_ancestors,
                );
                if !proc_ok {
                    return false;
                }
                host_matches_exact(target_host, query.domain.as_deref(), query.ip)
                    || query
                        .domain
                        .as_deref()
                        .is_some_and(|d| target_trie.matches(d))
            }
            Self::And(items) => {
                !items.is_empty() && items.iter().all(|e| e.matches_with_geo(query, geo_pack))
            }
            Self::Or(items) => items.iter().any(|e| e.matches_with_geo(query, geo_pack)),
            Self::Not(inner) => !inner.matches_with_geo(query, geo_pack),
            Self::Never => false,
        }
    }
}
