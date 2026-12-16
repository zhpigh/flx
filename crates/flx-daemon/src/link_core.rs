//! `flx-link-core` Runtime UDS Discovery & Zero-UI Control-Plane Facade.
//!
//! Combines:
//! 1. **Runtime UDS reuse (`LinkCoreClient`)**: discovers an already-running `flx` daemon over
//!    its `0600` Unix Domain Socket + capability token file, performs typed health probes, and
//!    invokes `sovereign.*` / `mesh.*` / `circle.*` / `transfer.*` / `feedback.*` RPCs without
//!    spawning duplicate background processes.
//! 2. **Compile-time primitives (`flx_mesh::link_core`)**: re-exports zero-UI sovereign identity,
//!    zero-trust channel, `sovereign.transfer.v1`, `ori.crdt.sync.v1`, and `CircleManager`
//!    hard isolation for standalone fallback when no daemon is running.

use std::fs;
use std::path::{Path, PathBuf};

use flx_core::cjson as json;
use flx_i18n::{ResponseCode, ResponseEnvelope};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::DaemonClient;

/// Re-export of the compile-time zero-UI L1 mesh/crypto/sync/transfer/circle boundary.
pub use flx_mesh::link_core::{
    LINK_CORE_API_VERSION, SCHEMA_FEEDBACK_V1, SCHEMA_ORI_CRDT_SYNC_V1, SCHEMA_TRANSFER_V1,
    channel, circle, crdt_sync, identity, transfer,
};

/// Default local Unix Domain Socket path for the `flx` daemon.
pub const DEFAULT_SOCKET_PATH: &str = "/tmp/flx.sock";

/// Default `0600` capability token file path for the `flx` daemon.
pub const DEFAULT_TOKEN_FILE: &str = "/tmp/flx.token";

/// Environment variable overriding the UDS socket path.
pub const ENV_SOCKET: &str = "FLX_SOCKET";

/// Environment variable supplying the capability token directly.
pub const ENV_TOKEN: &str = "FLX_TOKEN";

/// Environment variable overriding the `0600` capability token file path.
pub const ENV_TOKEN_FILE: &str = "FLX_TOKEN_FILE";

/// Typed health probe snapshot returned by [`LinkCoreClient::probe_health`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkHealth {
    pub reachable: bool,
    pub code: ResponseCode,
    pub socket_path: String,
    pub state_version: Option<u64>,
    pub mode: Option<String>,
    pub selected_outbound: Option<String>,
    pub active_locale: String,
    pub diagnostic: Option<String>,
}

/// Errors encountered when resolving local UDS socket or `0600` capability token credentials.
#[derive(Debug, thiserror::Error)]
pub enum LinkDiscoveryError {
    #[error("failed to read capability token file '{path}': {source}")]
    TokenFileRead {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("capability token file '{0}' is empty")]
    EmptyToken(String),
    #[error("capability token file '{0}' has unsafe permissions (mode {1:#o}; expected 0600)")]
    UnsafeTokenPermissions(String, u32),
}

/// Read a trimmed capability token from a `0600` file, refusing world/group-readable permissions
/// on Unix to prevent accidental credential leakage across local users.
pub fn read_capability_token_0600(token_file: &Path) -> Result<String, LinkDiscoveryError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let meta = fs::symlink_metadata(token_file).map_err(|source| {
            LinkDiscoveryError::TokenFileRead {
                path: token_file.display().to_string(),
                source,
            }
        })?;
        if meta.file_type().is_symlink() {
            return Err(LinkDiscoveryError::TokenFileRead {
                path: token_file.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "refusing symlink capability token file",
                ),
            });
        }
        let mode = meta.permissions().mode() & 0o777;
        if mode & 0o077 != 0 {
            return Err(LinkDiscoveryError::UnsafeTokenPermissions(
                token_file.display().to_string(),
                mode,
            ));
        }
    }
    let raw =
        fs::read_to_string(token_file).map_err(|source| LinkDiscoveryError::TokenFileRead {
            path: token_file.display().to_string(),
            source,
        })?;
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() {
        return Err(LinkDiscoveryError::EmptyToken(
            token_file.display().to_string(),
        ));
    }
    Ok(trimmed)
}

/// Thin runtime client facade over `flx`'s local `0600` Unix Domain Socket control plane.
#[derive(Debug, Clone)]
pub struct LinkCoreClient {
    socket_path: PathBuf,
    inner: DaemonClient,
}

impl LinkCoreClient {
    /// Construct a client with an explicit socket path and capability token.
    pub fn new(socket_path: impl AsRef<Path>, token: String, locale: Option<String>) -> Self {
        let path = socket_path.as_ref().to_path_buf();
        Self {
            inner: DaemonClient::new(&path, token, locale),
            socket_path: path,
        }
    }

    /// Construct a client by reading the `0600` capability token file.
    pub fn from_token_file(
        socket_path: impl AsRef<Path>,
        token_file: impl AsRef<Path>,
        locale: Option<String>,
    ) -> Result<Self, LinkDiscoveryError> {
        let token = read_capability_token_0600(token_file.as_ref())?;
        Ok(Self::new(socket_path, token, locale))
    }

    /// Discover a live local `flx` daemon from environment variables or canonical default paths
    /// (`FLX_SOCKET` -> `/tmp/flx.sock`; `FLX_TOKEN` or `FLX_TOKEN_FILE` -> `/tmp/flx.token`).
    pub fn from_env(locale: Option<String>) -> Result<Self, LinkDiscoveryError> {
        let socket = std::env::var(ENV_SOCKET)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SOCKET_PATH.to_string());
        if let Ok(tok) = std::env::var(ENV_TOKEN)
            && !tok.trim().is_empty()
        {
            return Ok(Self::new(socket, tok.trim().to_string(), locale));
        }
        let token_file = std::env::var(ENV_TOKEN_FILE)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_TOKEN_FILE.to_string());
        Self::from_token_file(socket, token_file, locale)
    }

    /// Return the configured local UDS socket path.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Access the underlying `DaemonClient`.
    pub fn daemon_client(&self) -> &DaemonClient {
        &self.inner
    }

    /// Execute any JSON-RPC 2.0 method against the live `flx` daemon.
    pub async fn call(&self, method: &str, params: Value) -> ResponseEnvelope {
        self.inner.call(method, params).await
    }

    /// Probe whether the local `flx` UDS daemon is reachable and authorized.
    ///
    /// Callers (`emo`, `mgo`, `ori`, `sen`, `jvs`) should inspect `health.reachable` and
    /// fall back cleanly to compile-time `flx_mesh::link_core` primitives when `false`.
    pub async fn probe_health(&self) -> LinkHealth {
        let env = self.inner.call("status", json!({})).await;
        let reachable = env.ok && env.code == ResponseCode::Ok;
        LinkHealth {
            reachable,
            code: env.code,
            socket_path: self.socket_path.display().to_string(),
            state_version: env.facts.get("state_version").and_then(Value::as_u64),
            mode: env
                .facts
                .get("mode")
                .and_then(Value::as_str)
                .map(str::to_string),
            selected_outbound: env
                .facts
                .get("selected_outbound")
                .and_then(Value::as_str)
                .map(str::to_string),
            active_locale: env.active_locale,
            diagnostic: env.diagnostic,
        }
    }

    /// Read sovereign Mesh status (`mesh.status`).
    pub async fn mesh_status(&self) -> ResponseEnvelope {
        self.call("mesh.status", json!({})).await
    }

    /// List verified Mesh peers (`mesh.peers`).
    pub async fn mesh_peers(&self) -> ResponseEnvelope {
        self.call("mesh.peers", json!({})).await
    }

    /// Inspect Liquid Mesh topology status (`liquid.status`).
    pub async fn liquid_status(&self) -> ResponseEnvelope {
        self.call("liquid.status", json!({})).await
    }

    /// Solve optimal QoS-aware path for a target (`liquid.route`).
    pub async fn liquid_route(&self, target: &str, qos_class: &str) -> ResponseEnvelope {
        self.call(
            "liquid.route",
            json!({ "target": target, "qos_class": qos_class }),
        )
        .await
    }

    /// List hard-isolated circles and cross-circle bridges (`circle.list`).
    pub async fn circle_list(&self) -> ResponseEnvelope {
        self.call("circle.list", json!({})).await
    }

    /// Query `sovereign.transfer.v1` transfer sessions (`transfer.status`).
    pub async fn transfer_status(&self, transfer_id: Option<&str>) -> ResponseEnvelope {
        let params = match transfer_id {
            Some(id) => json!({ "transfer_id": id }),
            None => json!({}),
        };
        self.call("transfer.status", params).await
    }

    /// Build a zero-outbound sanitized `sovereign.feedback.v1` preview (`feedback.preview`).
    pub async fn feedback_preview(&self, kind: &str, summary: &str) -> ResponseEnvelope {
        self.call(
            "feedback.preview",
            json!({ "kind": kind, "summary": summary }),
        )
        .await
    }
}
