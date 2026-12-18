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
    Sync(Box<SyncCommands>),
    Stream(Box<crate::args_parse_stream::StreamCommands>),
    Transfer(Box<crate::args_parse_transfer::TransferCommands>),
    Feedback {
        action: Box<FeedbackCommands>,
    },
    Mcp {
        confirm_ms: u64,
    },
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
    Friction {
        tool: String,
        summary: String,
        category: String,
        error_code: Option<String>,
        latency_ms: Option<u64>,
        retries: u32,
        list: bool,
    },
    Crash {
        dismiss: bool,
    },
}

pub enum SyncCiphertextSource {
    File(String),
    Stdin,
    Inline(String),
}

impl std::fmt::Debug for SyncCiphertextSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(path) => f.debug_tuple("File").field(path).finish(),
            Self::Stdin => f.write_str("Stdin"),
            Self::Inline(_) => f.write_str("Inline([REDACTED])"),
        }
    }
}

#[derive(Debug)]
pub enum SyncCommands {
    Send {
        topic: String,
        circle_id: Option<String>,
        target_peer_id: Option<String>,
        msg_id: String,
        ciphertext_source: SyncCiphertextSource,
        raw_bytes: bool,
        ttl_sec: Option<u64>,
        require_online: bool,
        actor: String,
        actor_id: String,
    },
}
