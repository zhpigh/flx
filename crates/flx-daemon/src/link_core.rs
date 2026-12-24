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

use std::fs::{self, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};

use flx_core::cjson as json;
use flx_i18n::{ResponseCode, ResponseEnvelope};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::client::DaemonClient;
pub use crate::server_uds::{
    default_client_runtime_dir, default_client_socket_and_token, default_runtime_dir,
    default_socket_path, default_token_file,
};
#[path = "link_core_conn_roam.rs"]
mod conn_roam_facade;
#[path = "link_core_stream.rs"]
mod stream_facade;
#[path = "link_core_sync.rs"]
mod sync_facade;
#[path = "link_core_transfer.rs"]
mod transfer_facade;
#[path = "link_core_w73.rs"]
mod w73_facade;
#[path = "link_core_w74.rs"]
mod w74_facade;

pub use crate::stream_pipe::{
    DEFAULT_CONTROL_MAX_AGE_MS, DEFAULT_REALTIME_MAX_AGE_MS, DEFAULT_STREAM_RECV_LIMIT,
    DEFAULT_STREAM_TTL_SECS, MAX_ACTIVE_STREAMS, MAX_FRAME_MAX_AGE_MS, MAX_FRAMES_PER_LANE,
    MAX_STREAM_PAYLOAD_BYTES, MAX_STREAM_RECV_LIMIT, MAX_STREAM_TTL_SECS,
    SCHEMA_SOVEREIGN_STREAM_V1,
};
pub use crate::sync_pipe::{
    DEFAULT_SYNC_TTL_SECS, MAX_PENDING_PER_TOPIC, MAX_SYNC_PAYLOAD_BYTES, MAX_SYNC_TTL_SECS,
    MAX_TOPICS, SCHEMA_SOVEREIGN_SYNC_V1,
};
pub use crate::transfer_pipe::{
    DEFAULT_PIPE_CHUNK_BYTES, DEFAULT_TRANSFER_TTL_SECS, MAX_ACTIVE_TRANSFERS,
    MAX_HISTORY_TRANSFERS, MAX_PIPE_CHUNK_BYTES, MAX_TRANSFER_FILE_BYTES, MAX_TRANSFER_TTL_SECS,
    OBJECT_STREAM_MAX_INFLIGHT_CHUNKS,
};
pub use crate::tunnel::{
    DEFAULT_DB_KEEPALIVE_SECS, DEFAULT_DB_MAX_IDLE_SECS, DEFAULT_TUNNEL_TTL_SECS, MAX_TUNNEL_HOPS,
    MAX_TUNNEL_TTL_SECS, MAX_TUNNELS, TunnelInfo, TunnelVia,
};
pub use conn_roam_facade::{
    ConnCloseAllParams, ConnListParams, NetworkRoamParams, TunnelOpenParams, close_tunnel,
    conn_close, conn_close_all, conn_list, conn_stats, list_tunnels, network_roam,
    network_roam_status, open_tunnel, open_tunnel_with,
};
pub use stream_facade::{
    StreamFeedbackParams, StreamOpenParams, StreamRecvParams, StreamSendParams, StreamStatusParams,
    stream_close, stream_feedback, stream_open, stream_recv, stream_send, stream_status,
};
pub use sync_facade::{
    SyncAckParams, SyncRecvParams, SyncSendParams, sync_ack, sync_recv, sync_send, sync_status,
};
pub use transfer_facade::{
    TransferAcceptParams, TransferChunkParams, TransferListParams, TransferOfferParams,
    transfer_accept, transfer_cancel, transfer_chunk, transfer_list, transfer_offer,
    transfer_status,
};
pub use w73_facade::{
    DnsExplainSplitParams, DnsFlushCacheParams, StreamFecEncodeParams, StreamFecRecoverParams,
    StreamFecRecoverShard, StreamProbeParams, dns_cache_stats, dns_explain_split, dns_flush_cache,
    stream_fec_encode, stream_fec_recover, stream_probe,
};
pub use w74_facade::{
    FailoverEvaluateParams, SubScheduleSetParams, SubScheduleTickParams, health_evaluate_failover,
    health_failover_status, sub_schedule_set, sub_schedule_status, sub_schedule_tick,
};

/// Re-export of the compile-time zero-UI L1 mesh/crypto/sync/transfer/circle boundary.
pub use flx_mesh::link_core::{
    LINK_CORE_API_VERSION, SCHEMA_FEEDBACK_V1, SCHEMA_ORI_CRDT_SYNC_V1, SCHEMA_TRANSFER_V1,
    channel, circle, crdt_sync, identity, transfer,
};

/// Hard maximum byte size accepted for a `0600` capability token file (anti-OOM guard).
pub const MAX_CAPABILITY_TOKEN_FILE_BYTES: u64 = 4096;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const TOKEN_OPEN_FLAGS: i32 = 0x0100 | 0x0004; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const TOKEN_OPEN_FLAGS: i32 = 0o100000 | 0o4000; // O_NOFOLLOW (0x8000) | O_NONBLOCK (0x0800)
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const TOKEN_OPEN_FLAGS: i32 = 0x20000 | 0x0800; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "linux"
    ))
))]
const TOKEN_OPEN_FLAGS: i32 = 0;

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

/// Read a trimmed capability token from a regular `0600` file (`<= 4096` bytes), using
/// `O_NOFOLLOW | O_NONBLOCK` + `fstat` checks to block symlinks, FIFOs, loose/special mode bits,
/// and oversized files without TOCTOU races or blocking hangs.
pub fn read_capability_token_0600(token_file: &Path) -> Result<String, LinkDiscoveryError> {
    let path_str = token_file.display().to_string();
    let io_err = |source| LinkDiscoveryError::TokenFileRead {
        path: path_str.clone(),
        source,
    };
    let perm_err = |msg: &str| {
        io_err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            msg,
        ))
    };

    let pre = fs::symlink_metadata(token_file).map_err(io_err)?;
    if pre.file_type().is_symlink() {
        return Err(perm_err("refusing symlink capability token file"));
    }
    if !pre.file_type().is_file() {
        return Err(perm_err("refusing non-regular capability token file"));
    }

    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if TOKEN_OPEN_FLAGS != 0 {
            opts.custom_flags(TOKEN_OPEN_FLAGS);
        }
    }
    let file = match opts.open(token_file) {
        Ok(f) => f,
        Err(err) if matches!(err.raw_os_error(), Some(62 | 40)) => {
            return Err(perm_err("refusing symlink capability token file"));
        }
        Err(err) => return Err(io_err(err)),
    };
    let meta = file.metadata().map_err(io_err)?;
    if !meta.file_type().is_file() {
        return Err(perm_err("refusing non-regular capability token file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode() & 0o7777;
        if mode & 0o7077 != 0 {
            return Err(LinkDiscoveryError::UnsafeTokenPermissions(path_str, mode));
        }
    }
    if meta.len() > MAX_CAPABILITY_TOKEN_FILE_BYTES {
        return Err(io_err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "capability token file size {} exceeds {} byte cap",
                meta.len(),
                MAX_CAPABILITY_TOKEN_FILE_BYTES
            ),
        )));
    }
    let mut buf = Vec::with_capacity((meta.len() as usize).min(256));
    file.take(MAX_CAPABILITY_TOKEN_FILE_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(io_err)?;
    if buf.len() as u64 > MAX_CAPABILITY_TOKEN_FILE_BYTES {
        return Err(io_err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "capability token file grew beyond 4096 byte cap during read",
        )));
    }
    let raw = String::from_utf8(buf).map_err(|_| {
        io_err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "capability token file is not valid UTF-8",
        ))
    })?;
    let trimmed = raw.trim().to_string();
    if trimmed.is_empty() {
        return Err(LinkDiscoveryError::EmptyToken(path_str));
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

    /// Discover a live local `flx` daemon from environment variables or canonical per-user private
    /// default paths (`FLX_SOCKET` -> [`default_socket_path`]; `FLX_TOKEN` or `FLX_TOKEN_FILE` ->
    /// [`default_token_file`]).
    pub fn from_env(locale: Option<String>) -> Result<Self, LinkDiscoveryError> {
        let (disc_socket, disc_token_file) = default_client_socket_and_token();
        let socket = std::env::var(ENV_SOCKET)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or(disc_socket);
        if let Ok(tok) = std::env::var(ENV_TOKEN)
            && !tok.trim().is_empty()
        {
            return Ok(Self::new(socket, tok.trim().to_string(), locale));
        }
        let token_file = std::env::var(ENV_TOKEN_FILE)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or(disc_token_file);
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

    /// Read live L1 tunnel, connection, split-DNS, and EWMA failover observability (`l1.observability`).
    pub async fn l1_observability(&self) -> ResponseEnvelope {
        self.call("l1.observability", json!({})).await
    }
}

/// Read live L1 multi-tunnel & failover observability via `LinkCoreClient` (`l1.observability`).
pub async fn l1_observability(client: &LinkCoreClient) -> ResponseEnvelope {
    client.l1_observability().await
}
