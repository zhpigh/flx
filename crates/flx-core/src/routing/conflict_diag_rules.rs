//! Pure-Rust zero-dependency rule subsumption, duplicate, and CIDR containment helpers
//! for `RuleAndSubDiagnostics` (Wave 22).

use crate::routing::rules_store::UserRuleCondition;
use crate::routing::service_packs::compile_service_pack_trie;
use crate::routing::trie::IpCidr;

pub(crate) fn norm_host(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

pub(crate) fn norm_proc(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

pub(crate) fn norm_path(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

pub(crate) fn conditions_equal(a: &UserRuleCondition, b: &UserRuleCondition) -> bool {
    match (a, b) {
        (UserRuleCondition::ServicePack { id: x }, UserRuleCondition::ServicePack { id: y }) => {
            x.trim().eq_ignore_ascii_case(y.trim())
        }
        (
            UserRuleCondition::AppProcess {
                name_or_bundle: x,
                include_children: cx,
            },
            UserRuleCondition::AppProcess {
                name_or_bundle: y,
                include_children: cy,
            },
        ) => x.trim().eq_ignore_ascii_case(y.trim()) && cx == cy,
        (
            UserRuleCondition::DomainSuffix { domain: x },
            UserRuleCondition::DomainSuffix { domain: y },
        ) => norm_host(x) == norm_host(y),
        (UserRuleCondition::IpCidr { cidr: x }, UserRuleCondition::IpCidr { cidr: y }) => {
            match (IpCidr::parse(x), IpCidr::parse(y)) {
                (Some(px), Some(py)) => px.subsumes(&py) && py.subsumes(&px),
                _ => x.trim().eq_ignore_ascii_case(y.trim()),
            }
        }
        (
            UserRuleCondition::ApiEndpoint {
                host: hx,
                port: px,
                path_prefix: path_x,
            },
            UserRuleCondition::ApiEndpoint {
                host: hy,
                port: py,
                path_prefix: path_y,
            },
        ) => {
            norm_host(hx) == norm_host(hy)
                && px == py
                && norm_path(path_x.as_deref()) == norm_path(path_y.as_deref())
        }
        (
            UserRuleCondition::ProcessAndTarget {
                process: px,
                target_host: tx,
            },
            UserRuleCondition::ProcessAndTarget {
                process: py,
                target_host: ty,
            },
        ) => norm_proc(px) == norm_proc(py) && norm_host(tx) == norm_host(ty),
        _ => false,
    }
}

pub(crate) fn condition_subsumes(earlier: &UserRuleCondition, later: &UserRuleCondition) -> bool {
    match (earlier, later) {
        (
            UserRuleCondition::DomainSuffix { domain: broad },
            UserRuleCondition::DomainSuffix { domain: narrow },
        ) => domain_suffix_covers(broad, narrow),
        (
            UserRuleCondition::DomainSuffix { domain: broad },
            UserRuleCondition::ApiEndpoint { host, .. },
        )
        | (
            UserRuleCondition::DomainSuffix { domain: broad },
            UserRuleCondition::ProcessAndTarget {
                target_host: host, ..
            },
        ) => domain_suffix_covers(broad, host),
        (
            UserRuleCondition::ApiEndpoint {
                host: h1,
                port: p1,
                path_prefix: path1,
            },
            UserRuleCondition::ApiEndpoint {
                host: h2,
                port: p2,
                path_prefix: path2,
            },
        ) => {
            norm_host(h1) == norm_host(h2)
                && (p1.is_none() || p1 == p2)
                && path_prefix_covers(path1.as_deref(), path2.as_deref())
        }
        (
            UserRuleCondition::ApiEndpoint {
                host: h1,
                port: None,
                path_prefix: None,
            },
            UserRuleCondition::ProcessAndTarget {
                target_host: h2, ..
            },
        ) => norm_host(h1) == norm_host(h2),
        (
            UserRuleCondition::AppProcess {
                name_or_bundle: p1,
                include_children: c1,
            },
            UserRuleCondition::AppProcess {
                name_or_bundle: p2,
                include_children: c2,
            },
        ) => p1.trim().eq_ignore_ascii_case(p2.trim()) && *c1 && !*c2,
        (
            UserRuleCondition::AppProcess {
                name_or_bundle: p1, ..
            },
            UserRuleCondition::ProcessAndTarget { process: p2, .. },
        ) => p1.trim().eq_ignore_ascii_case(p2.trim()),
        (UserRuleCondition::IpCidr { cidr: c1 }, UserRuleCondition::IpCidr { cidr: c2 }) => {
            match (IpCidr::parse(c1), IpCidr::parse(c2)) {
                (Some(p1), Some(p2)) => p1.subsumes(&p2),
                _ => false,
            }
        }
        (
            UserRuleCondition::ServicePack { id },
            UserRuleCondition::DomainSuffix { domain: host },
        )
        | (UserRuleCondition::ServicePack { id }, UserRuleCondition::ApiEndpoint { host, .. })
        | (
            UserRuleCondition::ServicePack { id },
            UserRuleCondition::ProcessAndTarget {
                target_host: host, ..
            },
        ) => {
            let h = norm_host(host);
            !h.is_empty()
                && compile_service_pack_trie(id.trim()).is_some_and(|trie| trie.matches(&h))
        }
        _ => false,
    }
}

fn domain_suffix_covers(broad_raw: &str, narrow_raw: &str) -> bool {
    let broad = norm_host(broad_raw);
    let narrow = norm_host(narrow_raw);
    if narrow.is_empty() {
        return false;
    }
    if broad == "*" || (broad.is_empty() && broad_raw.trim() == ".") {
        return true;
    }
    if broad.is_empty() {
        return false;
    }
    narrow == broad
        || (narrow.len() > broad.len()
            && narrow.ends_with(&broad)
            && narrow.as_bytes()[narrow.len() - broad.len() - 1] == b'.')
}

fn path_prefix_covers(broad: Option<&str>, narrow: Option<&str>) -> bool {
    let Some(b) = norm_path(broad) else {
        return true;
    };
    let Some(n) = norm_path(narrow) else {
        return false;
    };
    if b == "/" {
        n.starts_with('/')
    } else {
        n == b
            || (b.ends_with('/') && n.starts_with(b))
            || (n.len() > b.len() && n.starts_with(b) && n.as_bytes()[b.len()] == b'/')
    }
}

/// Normalize subscription URL strictly for internal equality grouping (NEVER returned to callers).
pub(crate) fn normalize_subscription_url_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return trimmed.to_string();
    };
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let clean_path = if path_and_query == "/" {
        ""
    } else {
        path_and_query
    };
    let mut out = String::with_capacity(trimmed.len());
    out.push_str(&scheme.to_ascii_lowercase());
    out.push_str("://");
    out.push_str(&authority.to_ascii_lowercase());
    out.push_str(clean_path);
    out
}
