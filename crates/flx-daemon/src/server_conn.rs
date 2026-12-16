//! Bounded per-connection JSON-RPC 2.0 loop over the local `0600` UDS control plane.

use std::collections::BTreeMap;
use std::sync::Arc;

use flx_core::cjson as json;
use flx_i18n::{EnvelopeInput, MessageKey, ResponseCode, ResponseEnvelope};
use serde_json::Value;
use tokio::io::BufReader;
use tokio::net::UnixStream;
use tokio::sync::{OwnedSemaphorePermit, watch};

use crate::handlers::dispatch_rpc_with_runtime;
use crate::protocol::{CapabilityToken, RpcResponse, parse_rpc_request_bytes};
use crate::runtime::DaemonRuntime;
use crate::server_uds::{
    FrameReadOutcome, UdsServerLimits, read_bounded_line, write_bounded_frame,
};

pub(crate) async fn handle_connection(
    stream: UnixStream,
    rt: DaemonRuntime,
    token: Arc<CapabilityToken>,
    mut shutdown_rx: watch::Receiver<bool>,
    limits: UdsServerLimits,
    _permit: OwnedSemaphorePermit,
) -> std::io::Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);

    loop {
        let raw_line = match read_bounded_line(
            &mut reader,
            limits.max_frame_bytes,
            limits.read_timeout,
            &mut shutdown_rx,
        )
        .await?
        {
            FrameReadOutcome::Line(bytes) => bytes,
            FrameReadOutcome::Eof | FrameReadOutcome::TimedOut | FrameReadOutcome::Shutdown => {
                break;
            }
            FrameReadOutcome::Oversized => {
                let response = build_parse_err_response(
                    &rt,
                    "frame",
                    "JSON-RPC request frame exceeds maximum byte limit",
                )
                .await;
                let mut encoded = serde_json::to_string(&response)?;
                encoded.push('\n');
                let _ = write_bounded_frame(
                    &mut writer,
                    encoded.as_bytes(),
                    limits.write_timeout,
                    &mut shutdown_rx,
                )
                .await;
                break;
            }
        };
        if raw_line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let response = match parse_rpc_request_bytes(&raw_line) {
            Ok(req) => {
                let id = req.id.clone();
                if !token.verify(req.token.as_deref()) {
                    let catalog = rt.cp.catalog().await;
                    let locale = req.locale.as_deref().unwrap_or("system");
                    let env = ResponseEnvelope::build(
                        &catalog,
                        locale,
                        EnvelopeInput {
                            ok: false,
                            code: ResponseCode::Unauthorized,
                            step_id: Some("auth".to_string()),
                            retryable: false,
                            facts: json!({}),
                            message_key: MessageKey::ErrUnauthorized,
                            params: BTreeMap::new(),
                            next_action_key: Some(MessageKey::NextCheckToken),
                            next_action_params: BTreeMap::new(),
                            diagnostic: Some("invalid or expired capability token".to_string()),
                        },
                    );
                    RpcResponse::from_envelope(id, env)
                } else {
                    let env = dispatch_rpc_with_runtime(&rt, &req).await;
                    RpcResponse::from_envelope(id, env)
                }
            }
            Err(err) => build_parse_err_response(&rt, "jsonrpc", &err).await,
        };

        let mut encoded = serde_json::to_string(&response)?;
        encoded.push('\n');
        if !write_bounded_frame(
            &mut writer,
            encoded.as_bytes(),
            limits.write_timeout,
            &mut shutdown_rx,
        )
        .await?
        {
            break;
        }
    }
    Ok(())
}

async fn build_parse_err_response(rt: &DaemonRuntime, field: &str, diag: &str) -> RpcResponse {
    let catalog = rt.cp.catalog().await;
    let env = ResponseEnvelope::build(
        &catalog,
        "en",
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InvalidArgument,
            step_id: Some("rpc.parse".to_string()),
            retryable: false,
            facts: json!({}),
            message_key: MessageKey::ErrInvalidArgument,
            params: flx_i18n::params(&[("field", field)]),
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(diag.to_string()),
        },
    );
    RpcResponse::from_envelope(Value::Null, env)
}
