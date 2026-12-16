use std::collections::BTreeMap;
use std::path::Path;

use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

use crate::protocol::{RpcRequest, RpcResponse};

/// Lightweight async JSON-RPC 2.0 client over the local Unix Domain Socket.
#[derive(Debug, Clone)]
pub struct DaemonClient {
    socket_path: std::path::PathBuf,
    token: String,
    locale: Option<String>,
}

impl DaemonClient {
    pub fn new(socket_path: impl AsRef<Path>, token: String, locale: Option<String>) -> Self {
        Self {
            socket_path: socket_path.as_ref().to_path_buf(),
            token,
            locale,
        }
    }

    pub async fn call(&self, method: &str, req_params: Value) -> ResponseEnvelope {
        self.call_with_locale(method, req_params, None).await
    }

    pub async fn call_with_locale(
        &self,
        method: &str,
        req_params: Value,
        locale_override: Option<String>,
    ) -> ResponseEnvelope {
        let effective_locale = locale_override.or_else(|| self.locale.clone());
        let stream = match UnixStream::connect(&self.socket_path).await {
            Ok(s) => s,
            Err(err) => {
                let catalog = LocaleCatalog::new();
                let loc = effective_locale.as_deref().unwrap_or("system");
                let sock_s = self.socket_path.display().to_string();
                return ResponseEnvelope::build(
                    &catalog,
                    loc,
                    EnvelopeInput {
                        ok: false,
                        code: ResponseCode::DaemonUnreachable,
                        step_id: Some("uds.connect".to_string()),
                        retryable: true,
                        facts: json!({ "socket": sock_s }),
                        message_key: MessageKey::ErrDaemonUnreachable,
                        params: params(&[("socket", &sock_s)]),
                        next_action_key: Some(MessageKey::NextStartDaemon),
                        next_action_params: BTreeMap::new(),
                        diagnostic: Some(err.to_string()),
                    },
                );
            }
        };

        let request = RpcRequest {
            jsonrpc: "2.0".to_string(),
            id: json!(1),
            method: method.to_string(),
            params: req_params,
            token: Some(self.token.clone()),
            locale: effective_locale,
        };

        let (reader, mut writer) = stream.into_split();
        let Ok(mut line) = serde_json::to_string(&request) else {
            return internal_client_err("failed to serialize request");
        };
        line.push('\n');
        if let Err(err) = writer.write_all(line.as_bytes()).await {
            return internal_client_err(&err.to_string());
        }
        let _ = writer.flush().await;

        let mut lines = BufReader::new(reader).lines();
        match lines.next_line().await {
            Ok(Some(raw)) => match flx_core::parse_strict_json_str::<RpcResponse>(&raw) {
                Ok(resp) => resp.result,
                Err(err) => internal_client_err(&err.to_string()),
            },
            Ok(None) => internal_client_err("daemon closed connection unexpectedly"),
            Err(err) => internal_client_err(&err.to_string()),
        }
    }
}

fn internal_client_err(diag: &str) -> ResponseEnvelope {
    let catalog = LocaleCatalog::new();
    ResponseEnvelope::build(
        &catalog,
        "system",
        EnvelopeInput {
            ok: false,
            code: ResponseCode::InternalError,
            step_id: Some("uds.client".to_string()),
            retryable: true,
            facts: json!({}),
            message_key: MessageKey::ErrInternal,
            params: BTreeMap::new(),
            next_action_key: Some(MessageKey::NextStartDaemon),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(diag.to_string()),
        },
    )
}
