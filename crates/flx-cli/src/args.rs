use std::io::{self, Write};

use crate::args_parse::parse_cli_args;

#[derive(Debug)]
pub struct Cli {
    pub json: bool,
    pub socket: String,
    pub token_file: String,
    pub token: Option<String>,
    pub locale: Option<String>,
    pub command: Commands,
}

#[derive(Debug)]
pub struct CliParseError {
    pub message: String,
    pub is_error: bool,
}

impl CliParseError {
    pub fn help(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            is_error: false,
        }
    }

    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
            is_error: true,
        }
    }

    pub const fn use_stderr(&self) -> bool {
        self.is_error
    }

    pub fn print(&self) -> io::Result<()> {
        if self.is_error {
            writeln!(io::stderr(), "{}", self.message)
        } else {
            writeln!(io::stdout(), "{}", self.message)
        }
    }
}

impl Cli {
    pub fn try_parse() -> Result<Self, CliParseError> {
        let raw: Vec<String> = std::env::args().skip(1).collect();
        parse_cli_args(&raw)
    }
}

#[derive(Debug)]
pub enum Commands {
    Daemon(Box<DaemonArgs>),
    Status {
        offline: bool,
    },
    Import {
        source: String,
    },
    Protocols {
        offline: bool,
    },
    Sysproxy {
        action: SysproxyCommands,
    },
    Relay(Box<RelayArgs>),
    Pair {
        action: PairCommands,
    },
    Rpc {
        method: &'static str,
        params: serde_json::Value,
    },
    BlobRpc(Box<BlobRpcCmd>),
    Feedback {
        action: Box<FeedbackCommands>,
    },
    Mcp(Box<McpArgs>),
    ZeroVpsPeer(Box<ZeroVpsPeerArgs>),
}

#[derive(Debug, Clone)]
pub struct ZeroVpsPeerArgs {
    pub circle_secret: String,
    pub node_id: String,
    pub virtual_ip: String,
    pub relay_url: Option<String>,
    pub ping_target: Option<String>,
    pub count: u16,
    pub timeout_ms: u64,
    pub wait_peer_ms: u64,
    pub serve_secs: u64,
    pub disable_stun: bool,
    pub enable_ipv6: bool,
}

#[derive(Debug, Clone)]
pub struct McpArgs {
    pub confirm_ms: u64,
    pub http_listen: Option<String>,
    pub allow_lan_circles: Vec<String>,
    pub allow_cidrs: Vec<String>,
    pub allow_loopback: bool,
    pub disable_tools: Vec<String>,
    pub enable_tools: Vec<String>,
    pub global_perm: Option<String>,
    pub strict_acl: bool,
    pub timeout_sec: u64,
}

impl Default for McpArgs {
    fn default() -> Self {
        Self {
            confirm_ms: 10_000,
            http_listen: None,
            allow_lan_circles: Vec::new(),
            allow_cidrs: Vec::new(),
            allow_loopback: true,
            disable_tools: Vec::new(),
            enable_tools: Vec::new(),
            global_perm: None,
            strict_acl: false,
            timeout_sec: 30,
        }
    }
}

#[derive(Debug)]
pub struct DaemonArgs {
    pub profile: Option<String>,
    pub confirm_ms: u64,
    pub mixed_listen: Option<String>,
    pub sysproxy: bool,
    pub sysproxy_snapshot: Option<String>,
}

#[derive(Debug)]
pub struct RelayArgs {
    pub listen: String,
    pub max_peers: usize,
    pub idle_timeout_secs: u64,
    pub resume_grace_secs: u64,
}

#[derive(Debug)]
pub enum SysproxyCommands {
    Status {
        offline: bool,
        snapshot: Option<String>,
    },
    Restore {
        offline: bool,
        snapshot: Option<String>,
    },
}

#[derive(Debug)]
pub enum PairCommands {
    Create {
        relay: Option<String>,
        ttl_secs: u64,
    },
    Inspect {
        uri: String,
    },
}

#[derive(Debug)]
pub enum FeedbackCommands {
    Preview {
        summary: String,
        kind: String,
        repro_steps: Vec<String>,
        error_code: Option<String>,
        contact: Option<String>,
        offline: bool,
    },
    Bundle {
        summary: String,
        kind: String,
        channel: String,
        out_dir: Option<String>,
        relay_url: Option<String>,
        consent: bool,
        offline: bool,
    },
}

pub enum BlobSource {
    File(String),
    Stdin,
    Inline(String),
}

impl std::fmt::Debug for BlobSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Stdin => f.write_str("Stdin"),
            Self::Inline(_) => f.write_str("Inline([REDACTED])"),
        }
    }
}

#[derive(Debug)]
pub struct BlobRpcCmd {
    pub method: &'static str,
    pub field: &'static str,
    pub params: serde_json::Value,
    pub source: BlobSource,
    pub raw_bytes: bool,
    pub max_raw_bytes: usize,
    pub max_b64_bytes: usize,
    pub fill_chunk_sha256: bool,
}
