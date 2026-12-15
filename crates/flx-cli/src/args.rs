use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "flxctl",
    version,
    about = "flx Apache-2.0 single-core VPN & AI-safe network control plane"
)]
pub struct Cli {
    /// Emit machine-readable two-layer JSON envelope
    #[arg(long, global = true)]
    pub json: bool,

    /// Path to daemon Unix Domain Socket
    #[arg(long, global = true, default_value = "/tmp/flx.sock")]
    pub socket: String,

    /// Path to daemon capability token file
    #[arg(long, global = true, default_value = "/tmp/flx.token")]
    pub token_file: String,

    /// Explicit capability token override
    #[arg(long, global = true)]
    pub token: Option<String>,

    /// Locale override (`system` or BCP-47 tag)
    #[arg(long, global = true)]
    pub locale: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Run the local 0600 UDS daemon
    Daemon {
        /// Optional path to persist profile JSON
        #[arg(long)]
        profile: Option<String>,
        /// 2PC dead-man's switch confirmation window in milliseconds
        #[arg(long, default_value_t = 10_000)]
        confirm_ms: u64,
        /// Optional Mixed proxy inbound bind address (e.g. `127.0.0.1:7890` or `127.0.0.1:0`)
        #[arg(long)]
        mixed_listen: Option<String>,
        /// Explicitly configure host OS system proxy with crash-safe 0600 snapshot & auto-restore on exit
        #[arg(long, default_value_t = false)]
        sysproxy: bool,
        /// Optional path for the crash-safe OS system proxy snapshot JSON file
        #[arg(long)]
        sysproxy_snapshot: Option<String>,
    },
    /// Show control-plane status
    Status {
        /// Read local default status without connecting to daemon
        #[arg(long)]
        offline: bool,
    },
    /// List configured outbound nodes
    Nodes,
    /// Import nodes from share URI, Clash YAML, or Sing-box JSON (string or file path)
    Import {
        /// Share URI string or path to file
        source: String,
    },
    /// Diagnose a single URL end-to-end
    Diagnose {
        url: String,
        #[arg(long, default_value_t = 2000)]
        timeout_ms: u64,
    },
    /// Switch routing mode (rule | global | direct)
    Mode {
        mode: String,
        #[arg(long, default_value = "human")]
        actor: String,
        #[arg(long, default_value = "cli mode switch")]
        reason: String,
    },
    /// Confirm a pending 2PC transaction before dead-man's switch expiry
    Confirm {
        tx_id: String,
        #[arg(long, default_value = "ai")]
        actor: String,
    },
    /// Roll back to latest or specific immutable snapshot
    Rollback {
        snapshot_id: Option<String>,
        #[arg(long, default_value = "cli rollback")]
        reason: String,
    },
    /// Manage ephemeral TTL rule leases
    Lease {
        #[command(subcommand)]
        action: LeaseCommands,
    },
    /// Manage AI-isolated local proxy ports (`127.0.0.1:0`)
    IsolatedProxy {
        #[command(subcommand)]
        action: IsolatedProxyCommands,
    },
    /// Inspect structured redacted audit log
    Audit,
    /// Set persisted 6-tier theme preference (system | light | dark | midnight | warm-paper | high-contrast)
    Theme { value: String },
    /// Set persisted locale preference (`system` or BCP-47 tag)
    Locale { value: String },
    /// Show supported protocols, transports, and encrypted DNS capabilities
    Protocols {
        /// Emit built-in capabilities locally without connecting to daemon
        #[arg(long)]
        offline: bool,
    },
    /// Show EWMA quality scores or run live TCP probes against configured nodes
    Ewma {
        #[arg(long)]
        probe: bool,
    },
    /// Show live Mixed inbound port, active connections, and last selective invalidation
    Inbound,
    /// Inspect or update Kill Switch armed / tunnel health state
    Killswitch {
        #[arg(long)]
        armed: Option<bool>,
        #[arg(long)]
        healthy: Option<bool>,
    },
    /// Inspect or evaluate network Scene auto-switching rules
    Scene {
        #[arg(long)]
        ssid: Option<String>,
        #[arg(long)]
        interface: Option<String>,
    },
    /// Run one-click self-healing connectivity escalation ladder for a target
    Heal {
        /// Target `host:port` or URL to probe and heal
        target: String,
        #[arg(long, default_value_t = 1500)]
        timeout_ms: u64,
        #[arg(long, default_value_t = 100)]
        min_kbps: u32,
    },
    /// Manage zero-config universal P2P Mesh (`flx-mesh`)
    Mesh {
        #[command(subcommand)]
        action: MeshCommands,
    },
    /// AI intent-level connectivity (TTL-scoped isolated proxy or overlay lease)
    Intent {
        #[command(subcommand)]
        action: IntentCommands,
    },
    /// Inspect live OS system proxy state or restore from crash-safe snapshot
    Sysproxy {
        #[command(subcommand)]
        action: SysproxyCommands,
    },
    /// Run zero-storage pure-ciphertext self-hosted relay server
    Relay {
        /// TCP listen address (e.g. `127.0.0.1:0` or `0.0.0.0:443`)
        #[arg(long, default_value = "127.0.0.1:0")]
        listen: String,
        /// Mobile disconnect Socket Resume Grace window in seconds
        #[arg(long, default_value_t = 30)]
        resume_grace_secs: u64,
    },
    /// Create or inspect one-time `flx://pair?...` pairing URIs (offline, zero audit plaintext)
    Pair {
        #[command(subcommand)]
        action: PairCommands,
    },
    /// Liquid Mesh per-destination cascading egress & shortest/fastest path control
    Liquid {
        #[command(subcommand)]
        action: LiquidCommands,
    },
    /// Run native stdio JSON-RPC 2.0 MCP server (16 tools)
    Mcp {
        /// 2PC confirmation window in ms when running standalone embedded mode
        #[arg(long, default_value_t = 10_000)]
        confirm_ms: u64,
    },
}

#[derive(Debug, Subcommand)]
pub enum LeaseCommands {
    List,
    Revoke { lease_id: String },
}

#[derive(Debug, Subcommand)]
pub enum IsolatedProxyCommands {
    Create {
        #[arg(long, default_value = "direct")]
        outbound: String,
        #[arg(long, default_value_t = 120)]
        ttl: u64,
        #[arg(long, default_value = "cli isolated proxy")]
        reason: String,
        #[arg(long, default_value = "ai")]
        actor: String,
    },
    List,
    Revoke {
        proxy_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum MeshCommands {
    /// Show sovereign node identity, CGNAT virtual IP, end-state truth, and exposed ports
    Status,
    /// List discovered/configured Mesh peers
    Peers,
    /// Expose a local service port to authorized Mesh peers (enforces PortExposureAcl)
    Expose {
        port: u16,
        /// Optional peer node IDs allowed to access this port (repeatable)
        #[arg(long = "peer")]
        allowed_peers: Vec<String>,
        #[arg(long, default_value = "mesh-service")]
        label: String,
        #[arg(long, default_value = "human")]
        actor: String,
        #[arg(long, default_value_t = false)]
        allow_high_risk: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum IntentCommands {
    /// Request an intent-level connection (anti-self-lockout + TTL + human-preemptible)
    Connect {
        target: String,
        #[arg(long)]
        region: Option<String>,
        #[arg(long)]
        capability: Option<String>,
        #[arg(long)]
        qos: Option<String>,
        #[arg(long)]
        max_latency_ms: Option<u32>,
        #[arg(long, default_value_t = 120)]
        ttl: u64,
        #[arg(long, default_value = "ai")]
        actor: String,
        #[arg(long, default_value = "cli intent connect")]
        reason: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SysproxyCommands {
    /// Inspect real OS system proxy state (read-only) and snapshot file presence
    Status {
        /// Probe host OS directly without connecting to daemon
        #[arg(long)]
        offline: bool,
        /// Optional snapshot file path to inspect when running offline
        #[arg(long)]
        snapshot: Option<String>,
    },
    /// Restore original OS system proxy settings from active manager or crash-recovery snapshot
    Restore {
        /// Restore directly from a snapshot file without requiring a running daemon
        #[arg(long)]
        offline: bool,
        /// Snapshot file path for offline crash-recovery restore
        #[arg(long)]
        snapshot: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum LiquidCommands {
    /// Inspect Liquid Mesh trust-circle status, verified egress count, and hysteresis stats
    Status,
    /// Solve optimal per-destination QoS-aware path across local direct, peer cascades, and upstreams
    Route {
        /// Destination host or URL (fail-closed canonical validation)
        target: String,
        /// Optional QoS lane (ControlTunnel | Signaling | RealtimeAv | ObjectStream | Bulk | ...)
        #[arg(long)]
        qos: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum PairCommands {
    /// Generate a one-time `flx://pair?...` URI with CSPRNG 256-bit routing token
    Create {
        /// Optional relay endpoint URL; omits to auto-select from built-in RelayPool
        #[arg(long)]
        relay: Option<String>,
        /// Expiration TTL in seconds (1..=86400)
        #[arg(long, default_value_t = 300)]
        ttl_secs: u64,
    },
    /// Validate and inspect a `flx://pair?...` URI without retaining plaintext token
    Inspect {
        /// One-time `flx://pair?...` URI to validate
        uri: String,
    },
}
