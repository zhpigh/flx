//! Controlled safe fetcher & RSI #27 atomic cache for Clash `proxy-providers` and `rule-providers`.
//!
//! Enforces:
//! - Strict relative path confinement inside `cache_dir` (rejects `../`, absolute paths, symlinks)
//! - SSRF validation + clean UDP `BootstrapResolver` + `curl -q -g --noproxy * -K -` IP pinning
//! - 4 MiB OOM streaming cap on HTTP fetches and bounded `O_NOFOLLOW` reads on `type: file`
//! - RSI #27 `.tmp.<pid>.<atomic_seq>` + `sync_all` + `rename` atomic cache writes

use std::path::{Path, PathBuf};

use flx_core::config::clash_providers::{
    ClashProxyProvider, ClashRuleProvider, ProviderSourceType,
    ensure_confined_provider_parent_dirs, parse_rule_provider_payload,
    resolve_confined_provider_path,
};
use flx_core::config::persistence::{
    read_regular_file_nofollow_bounded, write_atomic_file_no_backup,
};
use flx_core::{GuardrailError, OutboundNode, RouteRule};
use flx_proto::BootstrapResolver;

use crate::http_fetch::fetch_bytes_hardened;
use crate::sub_parse::parse_subscription_body;

/// Hard size cap for a single `proxy-providers` or `rule-providers` payload (4 MiB).
pub const MAX_PROVIDER_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Result of fetching/loading & caching a Clash `proxy-providers` entry.
#[derive(Debug, Clone)]
pub struct FetchedProxyProvider {
    pub provider_name: String,
    pub nodes: Vec<OutboundNode>,
    pub cache_path: Option<PathBuf>,
    pub loaded_from_cache: bool,
}

/// Result of fetching/loading & caching a Clash `rule-providers` entry.
#[derive(Debug, Clone)]
pub struct FetchedRuleProvider {
    pub provider_name: String,
    pub rules: Vec<RouteRule>,
    pub cache_path: Option<PathBuf>,
    pub loaded_from_cache: bool,
}

/// Safely fetch (or load from confined local file) and atomically cache a Clash `proxy-providers` entry.
pub async fn fetch_and_cache_proxy_provider(
    provider: &ClashProxyProvider,
    cache_dir: &Path,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
) -> Result<FetchedProxyProvider, GuardrailError> {
    let cache_path = resolve_optional_cache_path(cache_dir, provider.path.as_deref())?;
    let (raw_text, loaded_from_cache) = load_provider_payload(
        provider.source_type,
        provider.url.as_deref(),
        cache_dir,
        provider.path.as_deref(),
        timeout_secs,
        allow_loopback_initial,
        resolver,
    )
    .await?;

    let parsed = parse_subscription_body(&raw_text, &provider.name)?;
    Ok(FetchedProxyProvider {
        provider_name: provider.name.clone(),
        nodes: parsed.nodes,
        cache_path,
        loaded_from_cache,
    })
}

/// Safely fetch (or load from confined local file) and atomically cache a Clash `rule-providers` entry.
pub async fn fetch_and_cache_rule_provider(
    provider: &ClashRuleProvider,
    target_outbound: &str,
    cache_dir: &Path,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
) -> Result<FetchedRuleProvider, GuardrailError> {
    let cache_path = resolve_optional_cache_path(cache_dir, provider.path.as_deref())?;
    let (raw_text, loaded_from_cache) = load_provider_payload(
        provider.source_type,
        provider.url.as_deref(),
        cache_dir,
        provider.path.as_deref(),
        timeout_secs,
        allow_loopback_initial,
        resolver,
    )
    .await?;

    let rules = parse_rule_provider_payload(
        &provider.name,
        provider.behavior,
        &raw_text,
        target_outbound,
    )
    .map_err(|e| GuardrailError::invalid_argument("rule_provider", &e.to_string()))?;

    Ok(FetchedRuleProvider {
        provider_name: provider.name.clone(),
        rules,
        cache_path,
        loaded_from_cache,
    })
}

fn resolve_optional_cache_path(
    cache_dir: &Path,
    rel_opt: Option<&str>,
) -> Result<Option<PathBuf>, GuardrailError> {
    match rel_opt {
        Some(rel) => resolve_confined_provider_path(cache_dir, rel)
            .map(Some)
            .map_err(|e| GuardrailError::invalid_argument("path", &e.to_string())),
        None => Ok(None),
    }
}

async fn load_provider_payload(
    source_type: ProviderSourceType,
    url_opt: Option<&str>,
    cache_dir: &Path,
    rel_path: Option<&str>,
    timeout_secs: u64,
    allow_loopback_initial: bool,
    resolver: &BootstrapResolver,
) -> Result<(String, bool), GuardrailError> {
    match source_type {
        ProviderSourceType::File => {
            let rel = rel_path.ok_or_else(|| {
                GuardrailError::invalid_argument("path", "file provider requires a relative path")
            })?;
            let path = resolve_confined_provider_path(cache_dir, rel)
                .map_err(|e| GuardrailError::invalid_argument("path", &e.to_string()))?;
            let bytes = read_regular_file_nofollow_bounded(&path, MAX_PROVIDER_BODY_BYTES as u64)
                .map_err(|e| GuardrailError::invalid_argument("path", &e.to_string()))?;
            let text = String::from_utf8(bytes).map_err(|_| {
                GuardrailError::invalid_argument("path", "provider file is not valid UTF-8")
            })?;
            Ok((text, true))
        }
        ProviderSourceType::Http => {
            let url = url_opt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    GuardrailError::invalid_argument("url", "http provider requires a URL")
                })?;
            let fetched = fetch_bytes_hardened(
                url,
                MAX_PROVIDER_BODY_BYTES,
                timeout_secs,
                allow_loopback_initial,
                resolver,
            )
            .await?;
            let text = String::from_utf8(fetched.body.clone()).map_err(|_| {
                GuardrailError::sub_fetch_failed(
                    &fetched.initial_host,
                    "provider HTTP payload is not valid UTF-8",
                )
            })?;
            if let Some(rel) = rel_path {
                let path = ensure_confined_provider_parent_dirs(cache_dir, rel)
                    .map_err(|e| GuardrailError::invalid_argument("path", &e.to_string()))?;
                write_atomic_file_no_backup(&path, &fetched.body)
                    .map_err(|e| GuardrailError::invalid_argument("path", &e.to_string()))?;
            }
            Ok((text, false))
        }
    }
}
