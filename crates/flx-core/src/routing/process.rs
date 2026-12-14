//! Application & process-tree matching framework with safe local TCP port -> process lookup.
//!
//! Supports `AppProcess { name_or_bundle, include_children }` matching against both direct
//! process names / macOS bundle IDs and ancestor process chains, keeping 100% zero `unsafe`.

use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};

use serde::Serialize;

/// Parent process descriptor in a process inheritance chain (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessAncestor {
    pub pid: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
}

/// Verified local socket owner process identity with ancestor chain (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessIdentity {
    pub pid: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ancestors: Vec<ProcessAncestor>,
}

impl ProcessIdentity {
    /// Collect flattened ancestor names and bundle IDs for fast `RouteQuery` evaluation.
    pub fn ancestor_tokens(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.ancestors.len() * 2);
        for anc in &self.ancestors {
            if !anc.name.is_empty() {
                out.push(anc.name.clone());
            }
            if let Some(ref bid) = anc.bundle_id
                && !bid.is_empty()
            {
                out.push(bid.clone());
            }
        }
        out
    }

    /// Primary name or bundle identifier list for `RouteQuery`.
    pub fn self_tokens(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(2);
        if !self.name.is_empty() {
            out.push(self.name.clone());
        }
        if let Some(ref bid) = self.bundle_id
            && !bid.is_empty()
        {
            out.push(bid.clone());
        }
        out
    }
}

/// Evaluate whether `name_or_bundle` matches a request's application name or ancestor chain.
pub fn process_matches(
    pattern: &str,
    include_children: bool,
    app_name: Option<&str>,
    ancestors: &[String],
) -> bool {
    let needle = normalize_app_token(pattern);
    if needle.is_empty() {
        return false;
    }
    if let Some(app) = app_name
        && normalize_app_token(app) == needle
    {
        return true;
    }
    if include_children {
        for anc in ancestors {
            if normalize_app_token(anc) == needle {
                return true;
            }
        }
    }
    false
}

fn normalize_app_token(raw: &str) -> String {
    let trimmed = raw.trim();
    let base = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches(".app")
        .trim_end_matches(".APP");
    base.to_ascii_lowercase()
}

/// Abstraction resolving a local loopback TCP client `SocketAddr` to its owning OS process.
pub trait ProcessResolver: Send + Sync + fmt::Debug {
    fn resolve_local_tcp_peer(&self, local_peer: SocketAddr) -> Option<ProcessIdentity>;
}

/// Default no-op resolver for environments where per-socket process inspection is disabled.
#[derive(Debug, Default)]
pub struct NoopProcessResolver;

impl ProcessResolver for NoopProcessResolver {
    fn resolve_local_tcp_peer(&self, _local_peer: SocketAddr) -> Option<ProcessIdentity> {
        None
    }
}

/// Deterministic in-memory local TCP port -> `ProcessIdentity` resolver for unit/E2E verification.
#[derive(Debug, Default, Clone)]
pub struct InMemoryProcessResolver {
    ports: Arc<RwLock<HashMap<u16, ProcessIdentity>>>,
}

impl InMemoryProcessResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bind_port(&self, local_port: u16, identity: ProcessIdentity) {
        if let Ok(mut guard) = self.ports.write() {
            guard.insert(local_port, identity);
        }
    }

    pub fn clear_port(&self, local_port: u16) {
        if let Ok(mut guard) = self.ports.write() {
            guard.remove(&local_port);
        }
    }
}

impl ProcessResolver for InMemoryProcessResolver {
    fn resolve_local_tcp_peer(&self, local_peer: SocketAddr) -> Option<ProcessIdentity> {
        self.ports
            .read()
            .ok()
            .and_then(|g| g.get(&local_peer.port()).cloned())
    }
}

/// Zero-unsafe macOS local TCP socket -> process resolver (reads local port owner & parent chain).
#[derive(Debug, Default)]
pub struct MacOsProcessResolver;

impl ProcessResolver for MacOsProcessResolver {
    fn resolve_local_tcp_peer(&self, local_peer: SocketAddr) -> Option<ProcessIdentity> {
        #[cfg(target_os = "macos")]
        {
            resolve_macos_port_owner(local_peer.port())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = local_peer;
            None
        }
    }
}

#[cfg(target_os = "macos")]
fn resolve_macos_port_owner(local_port: u16) -> Option<ProcessIdentity> {
    use std::process::Command;

    let out = Command::new("/usr/sbin/lsof")
        .args([
            "-nP",
            "-iTCP",
            "-sTCP:ESTABLISHED",
            "-Fpc",
            &format!("-iTCP:{local_port}"),
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let self_pid = std::process::id();
    let mut current_pid: Option<u32> = None;
    let mut current_name: Option<String> = None;
    let mut matched: Option<(u32, String)> = None;
    for line in text.lines() {
        if let Some(p) = line.strip_prefix('p') {
            if let Some(pid) = current_pid
                && pid != self_pid
            {
                matched = Some((
                    pid,
                    current_name.take().unwrap_or_else(|| format!("pid-{pid}")),
                ));
                break;
            }
            current_pid = p.trim().parse::<u32>().ok();
            current_name = None;
        } else if let Some(c) = line.strip_prefix('c') {
            current_name = Some(c.trim().to_string());
        }
    }
    if matched.is_none()
        && let Some(pid) = current_pid
        && pid != self_pid
    {
        matched = Some((pid, current_name.unwrap_or_else(|| format!("pid-{pid}"))));
    }
    let (pid, name) = matched?;
    let ancestors = collect_macos_ancestors(pid);
    Some(ProcessIdentity {
        pid,
        name,
        bundle_id: None,
        ancestors,
    })
}

#[cfg(target_os = "macos")]
fn collect_macos_ancestors(start_pid: u32) -> Vec<ProcessAncestor> {
    use std::process::Command;

    let mut out = Vec::new();
    let mut cur = start_pid;
    for _ in 0..8 {
        let Ok(res) = Command::new("/bin/ps")
            .args(["-o", "ppid=,comm=", "-p", &cur.to_string()])
            .output()
        else {
            break;
        };
        if !res.status.success() {
            break;
        }
        let line = String::from_utf8_lossy(&res.stdout);
        let mut parts = line.trim().splitn(2, char::is_whitespace);
        let Some(ppid) = parts.next().and_then(|s| s.trim().parse::<u32>().ok()) else {
            break;
        };
        if ppid <= 1 || ppid == cur {
            break;
        }
        let pname = Command::new("/bin/ps")
            .args(["-o", "comm=", "-p", &ppid.to_string()])
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                (!s.is_empty()).then_some(s)
            })
            .unwrap_or_else(|| format!("pid-{ppid}"));
        out.push(ProcessAncestor {
            pid: ppid,
            name: pname,
            bundle_id: None,
        });
        cur = ppid;
    }
    out
}
