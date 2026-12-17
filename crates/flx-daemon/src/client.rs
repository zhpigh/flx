use std::collections::BTreeMap;
use std::path::Path;

use flx_core::cjson as json;
use flx_i18n::{
    EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, TextDirection, params,
};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::UnixStream;

use crate::protocol::RpcRequest;

/// Lightweight async JSON-RPC 2.0 client over the local Unix Domain Socket.
#[derive(Clone)]
pub struct DaemonClient {
    socket_path: std::path::PathBuf,
    token: String,
    locale: Option<String>,
}

impl std::fmt::Debug for DaemonClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DaemonClient")
            .field("socket_path", &self.socket_path)
            .field("token", &"[REDACTED]")
            .field("locale", &self.locale)
            .finish()
    }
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
        let (reader, mut writer) = match connect_local_ipc(&self.socket_path).await {
            Ok(pair) => pair,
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

        let Ok(mut line) = flx_core::to_compact_json_string(&request) else {
            return internal_client_err("failed to serialize request");
        };
        line.push('\n');
        if let Err(err) = writer.write_all(line.as_bytes()).await {
            return internal_client_err(&err.to_string());
        }
        let _ = writer.flush().await;

        let mut lines = BufReader::new(reader).lines();
        match lines.next_line().await {
            Ok(Some(raw)) => match parse_rpc_response_envelope(&raw) {
                Ok(env) => env,
                Err(err) => internal_client_err(&err),
            },
            Ok(None) => internal_client_err("daemon closed connection unexpectedly"),
            Err(err) => internal_client_err(&err.to_string()),
        }
    }
}

#[cfg(unix)]
async fn connect_local_ipc(
    socket_path: &Path,
) -> std::io::Result<(
    tokio::net::unix::OwnedReadHalf,
    tokio::net::unix::OwnedWriteHalf,
)> {
    let stream = UnixStream::connect(socket_path).await?;
    Ok(stream.into_split())
}

#[cfg(windows)]
async fn connect_local_ipc(
    socket_path: &Path,
) -> std::io::Result<(
    tokio::io::ReadHalf<tokio::net::windows::named_pipe::NamedPipeClient>,
    tokio::io::WriteHalf<tokio::net::windows::named_pipe::NamedPipeClient>,
)> {
    let stream = crate::server_ipc_win::connect_windows_pipe(socket_path).await?;
    Ok(tokio::io::split(stream))
}

#[inline(never)]
fn parse_rpc_response_envelope(raw: &str) -> Result<ResponseEnvelope, String> {
    let root: Value = flx_core::parse_strict_json_str(raw).map_err(|e| e.to_string())?;
    let res = root
        .get("result")
        .ok_or_else(|| "missing result in rpc response".to_string())?;
    let o = flx_core::JsonObj::from_value(res, false).map_err(|e| e.to_string())?;
    let code_s = o.req_str("code").map_err(|e| e.to_string())?;
    let code = match code_s.as_str() {
        "OK" => ResponseCode::Ok,
        "APPROVAL_REQUIRED" => ResponseCode::ApprovalRequired,
        "PINNED_BY_ANTI_SELF_LOCKOUT" => ResponseCode::PinnedByAntiSelfLockout,
        "ROLLBACK_TRIGGERED" => ResponseCode::RollbackTriggered,
        "UNAUTHORIZED" => ResponseCode::Unauthorized,
        "INVALID_ARGUMENT" => ResponseCode::InvalidArgument,
        "DAEMON_UNREACHABLE" => ResponseCode::DaemonUnreachable,
        "NOT_FOUND" => ResponseCode::NotFound,
        "CONFLICT" => ResponseCode::Conflict,
        "INTERNAL_ERROR" => ResponseCode::InternalError,
        _ => return Err(format!("unknown response code: {code_s}")),
    };
    let dir_s = o.req_str("direction").map_err(|e| e.to_string())?;
    let direction = match dir_s.as_str() {
        "ltr" => TextDirection::Ltr,
        "rtl" => TextDirection::Rtl,
        _ => return Err(format!("unknown direction: {dir_s}")),
    };
    let key_s = o.req_str("message_key").map_err(|e| e.to_string())?;
    let message_key =
        MessageKey::from_key_str(&key_s).ok_or_else(|| format!("unknown message_key: {key_s}"))?;
    let mut env_params = BTreeMap::new();
    if let Some(pm) = o.get("params").and_then(Value::as_object) {
        for (k, v) in pm {
            if let Some(vs) = v.as_str() {
                env_params.insert(k.clone(), vs.to_string());
            }
        }
    }
    Ok(ResponseEnvelope {
        ok: o.req_bool("ok").map_err(|e| e.to_string())?,
        code,
        step_id: o.opt_str("step_id").map_err(|e| e.to_string())?,
        retryable: o.req_bool("retryable").map_err(|e| e.to_string())?,
        facts: o.get("facts").cloned().unwrap_or(Value::Null),
        active_locale: o.req_str("active_locale").map_err(|e| e.to_string())?,
        direction,
        message_key,
        params: env_params,
        message: o.req_str("message").map_err(|e| e.to_string())?,
        next_action: o.opt_str("next_action").map_err(|e| e.to_string())?,
        diagnostic: o.opt_str("diagnostic").map_err(|e| e.to_string())?,
    })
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
