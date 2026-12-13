//! Local 0600 Unix Domain Socket control plane with capability token auth and JSON-RPC 2.0.

pub mod client;
pub mod handlers;
mod handlers_ops;
pub mod protocol;
pub mod server;

pub use client::DaemonClient;
pub use handlers::dispatch_rpc;
pub use protocol::{CapabilityToken, RpcRequest, RpcResponse};
pub use server::{DaemonConfig, DaemonError, DaemonHandle, start_daemon};
