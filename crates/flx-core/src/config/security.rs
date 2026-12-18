//! Config security helpers: untrusted option sanitization (P1-1), redacted node views (P1-3),
//! and RSI #09 secondary read-time host/port/control-character sanitization.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;

use crate::config::{OutboundNode, OutboundProtocol, Profile, is_info_placeholder_node};
use crate::host::extract_canonical_host;
use crate::routing::is_auto_policy_target;

pub use crate::config::persistence::{
    LoadRecoveryMeta, MAX_STATE_FILE_BYTES, backup_path_for, is_permission_refusal,
    is_valid_json_bytes, is_valid_profile_bytes, load_profile_with_recovery, path_exists_nofollow,
    read_regular_file_nofollow, read_regular_file_nofollow_bounded, write_atomic_restricted_file,
    write_atomic_restricted_file_checked,
};

/// Strip internal dialer-override keys (`protocol_plugin`, `dialer_override`, `outbound_override`)
/// from untrusted subscription/URI/YAML/JSON `transport_options` to prevent cleartext downgrade (P1-1).
pub fn strip_reserved_transport_options(opts: &mut BTreeMap<String, String>) {
    opts.retain(|k, _| {
        let norm = k.trim().to_ascii_lowercase().replace('-', "_");
        !matches!(
            norm.as_str(),
            "protocol_plugin" | "dialer_override" | "outbound_override"
        )
    });
}

/// Strip control characters (`\x00..=\x1f`, `\x7f`, Unicode control scalars) and trim outer whitespace.
pub fn sanitize_control_text(raw: &str) -> (String, bool) {
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim().to_string();
    let changed = trimmed != raw;
    (trimmed, changed)
}

/// Secondary read-time sanitization of an `OutboundNode` (`name`, `server`, `group`, `transport_options`).
/// Canonicalizes URL/host strings in `server` and returns the number of modified or stripped fields (RSI #09).
pub fn sanitize_outbound_node(node: &mut OutboundNode) -> usize {
    let mut changes = 0usize;
    let (clean_name, name_changed) = sanitize_control_text(&node.name);
    if name_changed {
        node.name = clean_name;
        changes += 1;
    }
    let (clean_server, server_changed) = sanitize_control_text(&node.server);
    if server_changed {
        node.server = clean_server;
        changes += 1;
    }
    if !matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) && !node.server.is_empty()
        && let Ok(canon) = extract_canonical_host(&node.server)
        && canon != node.server
    {
        node.server = canon;
        changes += 1;
    }
    if let Some(ref grp) = node.group {
        let (clean_grp, grp_changed) = sanitize_control_text(grp);
        if clean_grp.is_empty() {
            node.group = None;
            changes += 1;
        } else if grp_changed {
            node.group = Some(clean_grp);
            changes += 1;
        }
    }
    let before_opts = node.transport_options.len();
    strip_reserved_transport_options(&mut node.transport_options);
    if node.transport_options.len() < before_opts {
        changes += before_opts - node.transport_options.len();
    }
    let mut rebuilt = BTreeMap::new();
    let mut opt_changed = false;
    for (k, v) in &node.transport_options {
        let (ck, kc) = sanitize_control_text(k);
        let (cv, vc) = sanitize_control_text(v);
        if kc || vc {
            opt_changed = true;
            changes += 1;
        }
        if !ck.is_empty() {
            rebuilt.insert(ck, cv);
        } else {
            opt_changed = true;
        }
    }
    if opt_changed {
        node.transport_options = rebuilt;
    }
    changes
}

fn is_valid_loaded_node(node: &OutboundNode) -> bool {
    if node.name.is_empty() {
        return false;
    }
    if matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) {
        return true;
    }
    node.port > 0 && extract_canonical_host(&node.server).is_ok()
}

/// Secondary read-time sanitization & host/port validation of a persisted `Profile` (RSI #09).
/// Strips control chars, drops malformed non-builtin proxy nodes, and keeps `selected_outbound` valid.
pub fn sanitize_profile(profile: &mut Profile) -> usize {
    let mut changes = 0usize;
    let (clean_sel, sel_changed) = sanitize_control_text(&profile.selected_outbound);
    if sel_changed {
        profile.selected_outbound = if clean_sel.is_empty() {
            "direct".to_string()
        } else {
            clean_sel
        };
        changes += 1;
    }
    for node in &mut profile.nodes {
        changes += sanitize_outbound_node(node);
    }
    let before_len = profile.nodes.len();
    profile.nodes.retain(is_valid_loaded_node);
    let dropped = before_len - profile.nodes.len();
    if dropped > 0 {
        changes += dropped;
        let sel = &profile.selected_outbound;
        if !sel.eq_ignore_ascii_case("direct")
            && !sel.eq_ignore_ascii_case("reject")
            && !is_auto_policy_target(sel)
            && !profile.nodes.iter().any(|n| &n.name == sel)
        {
            profile.selected_outbound = "direct".to_string();
            changes += 1;
        }
    }
    changes
}

/// Returns `true` if a `transport_options` key holds sensitive credential material that MUST be
/// stripped from read-only `nodes.list` / MCP views (P1-3).
pub fn is_sensitive_transport_option_key(key: &str) -> bool {
    let norm = key.trim().to_ascii_lowercase().replace('-', "_");
    matches!(
        norm.as_str(),
        "password"
            | "uuid"
            | "auth"
            | "authorization"
            | "proxy_authorization"
            | "private_key"
            | "preshared_key"
            | "pre_shared_key"
            | "presharedkey"
            | "psk"
            | "token"
            | "secret"
            | "shared_secret"
            | "ipsec_psk"
            | "credential"
            | "obfs_password"
            | "salamander_password"
            | "ws_header_authorization"
            | "ws_header_proxy_authorization"
    ) || norm.ends_with("_password")
        || norm.ends_with("_authorization")
        || norm.ends_with("_secret")
        || norm.ends_with("_private_key")
        || norm.ends_with("_psk")
}

/// Redacted read-only wire view of an `OutboundNode` (RSI #06 Serialize-only, P1-3 zero plaintext leak).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutboundNodeView {
    pub name: String,
    pub protocol: OutboundProtocol,
    pub server: String,
    pub port: u16,
    pub has_credentials: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_ref: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub transport_options: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_rtt_ms: Option<u64>,
    pub is_info_node: bool,
    pub dialable: bool,
}

struct RedactedOpts<'a>(&'a BTreeMap<String, String>);

impl fmt::Debug for RedactedOpts<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut m = f.debug_map();
        for (k, v) in self.0 {
            let rv = if is_sensitive_transport_option_key(k) {
                "[REDACTED]"
            } else {
                v.as_str()
            };
            m.entry(&k.as_str(), &rv);
        }
        m.finish()
    }
}

impl fmt::Debug for OutboundNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OutboundNode")
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("server", &self.server)
            .field("port", &self.port)
            .field(
                "credential_ref",
                &self.credential_ref.as_ref().map(|_| "[REDACTED]"),
            )
            .field("transport_options", &RedactedOpts(&self.transport_options))
            .field("group", &self.group)
            .field("last_rtt_ms", &self.last_rtt_ms)
            .finish()
    }
}

impl OutboundNode {
    /// Build a redacted Serialize-only view safe for `nodes.list`, UI clients, and MCP `flx_list_nodes` (P1-3).
    pub fn to_redacted_view(&self) -> OutboundNodeView {
        let has_credentials = self
            .credential_ref
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            || self
                .transport_options
                .keys()
                .any(|k| is_sensitive_transport_option_key(k));
        let mut transport_options = BTreeMap::new();
        for (k, v) in &self.transport_options {
            if !is_sensitive_transport_option_key(k) {
                transport_options.insert(k.clone(), v.clone());
            }
        }
        OutboundNodeView {
            name: self.name.clone(),
            protocol: self.protocol,
            server: self.server.clone(),
            port: self.port,
            has_credentials,
            credential_ref: has_credentials.then(|| "[REDACTED]".to_string()),
            transport_options,
            group: self.group.clone(),
            last_rtt_ms: self.last_rtt_ms,
            is_info_node: is_info_placeholder_node(self),
            dialable: self.protocol.is_dialable(),
        }
    }
}
