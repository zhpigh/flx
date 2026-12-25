//! Pure-safe internal engine wrapper behind the `flx-ffi` C-ABI boundary.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use flx_core::{ControlPlane, Profile, RoutingMode, ThemeMode};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};
use tokio::runtime::Runtime;

use crate::tun_pump::TunFdPump;

/// Packed semantic ABI version matching `FLX_FFI_ABI_PACKED` in `packaging/ffi/flx_core.h`.
pub const FLX_FFI_ABI_MAJOR: u32 = 1;
pub const FLX_FFI_ABI_MINOR: u32 = 0;
pub const FLX_FFI_ABI_PATCH: u32 = 0;
pub const FLX_FFI_ABI_PACKED: u32 =
    (FLX_FFI_ABI_MAJOR << 16) | (FLX_FFI_ABI_MINOR << 8) | FLX_FFI_ABI_PATCH;

/// Status codes matching `enum flx_status` in `packaging/ffi/flx_core.h`.
pub const FLX_OK: i32 = 0;
pub const FLX_ERR_INVALID_ARG: i32 = -1;
pub const FLX_ERR_UNAUTHORIZED: i32 = -2;
pub const FLX_ERR_NOT_READY: i32 = -3;
pub const FLX_ERR_ALREADY_RUNNING: i32 = -4;
pub const FLX_ERR_TUN_FAILED: i32 = -5;
pub const FLX_ERR_RPC_FAILED: i32 = -6;
pub const FLX_ERR_CONFLICT: i32 = -7;
pub const FLX_ERR_OUT_OF_MEMORY: i32 = -8;
pub const FLX_ERR_INTERNAL: i32 = -99;

/// C socket-protection callback signature matching `flx_tunnel_protect_callback`.
pub type ProtectFn = unsafe extern "C" fn(i32, *mut std::ffi::c_void) -> i32;

#[derive(Debug, Default)]
pub(crate) struct TunnelState {
    pub running: bool,
    pub tun_handle: Option<isize>,
    pub config_json: Option<String>,
    pub protect_cb: Option<ProtectFn>,
    pub protect_user_data: usize,
    pub pump: Option<TunFdPump>,
}

/// Opaque embedded flx core engine instance owned across the C-ABI boundary.
#[derive(Debug)]
pub struct FlxEngine {
    pub(crate) tokio_rt: Option<Runtime>,
    pub(crate) runtime: DaemonRuntime,
    pub(crate) tunnel: Mutex<TunnelState>,
}

impl FlxEngine {
    /// Construct a new embedded engine from UTF-8 JSON configuration (`"{}"` or object).
    pub(crate) fn from_config_json(raw: &str) -> Result<Self, i32> {
        let trimmed = raw.trim();
        let cfg: Value = if trimmed.is_empty() {
            json!({})
        } else {
            flx_core::parse_strict_json_str(trimmed).map_err(|_| FLX_ERR_INVALID_ARG)?
        };
        if !cfg.is_object() {
            return Err(FLX_ERR_INVALID_ARG);
        }

        let mut profile = Profile::default();
        if let Some(mode_raw) = cfg.get("mode").and_then(Value::as_str) {
            profile.mode = RoutingMode::parse(mode_raw).map_err(|_| FLX_ERR_INVALID_ARG)?;
        }
        if let Some(theme_raw) = cfg.get("theme").and_then(Value::as_str) {
            profile.theme = ThemeMode::parse(theme_raw).map_err(|_| FLX_ERR_INVALID_ARG)?;
        }
        if let Some(locale_raw) = cfg.get("locale").and_then(Value::as_str) {
            profile
                .set_locale(locale_raw)
                .map_err(|_| FLX_ERR_INVALID_ARG)?;
        }
        let confirm_ms = cfg
            .get("confirm_ms")
            .and_then(Value::as_u64)
            .unwrap_or(10_000);

        let tokio_rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| FLX_ERR_INTERNAL)?;

        let cp = ControlPlane::new(profile, Duration::from_millis(confirm_ms));
        let runtime = DaemonRuntime::new(cp);

        Ok(Self {
            tokio_rt: Some(tokio_rt),
            runtime,
            tunnel: Mutex::new(TunnelState::default()),
        })
    }

    /// Parse and execute a JSON-RPC request against `DaemonRuntime`, returning `(status_code, envelope_json)`.
    pub(crate) fn handle_rpc_str(&self, raw: &str) -> (i32, String) {
        let parsed: Value = match flx_core::parse_strict_json_str::<Value>(raw) {
            Ok(v) if v.is_object() => v,
            _ => {
                return (
                    FLX_ERR_INVALID_ARG,
                    build_error_envelope_json(
                        ResponseCode::InvalidArgument,
                        MessageKey::ErrInvalidArgument,
                        params(&[("field", "rpc_request_json")]),
                        "malformed JSON-RPC request payload",
                    ),
                );
            }
        };

        let Some(method) = parsed.get("method").and_then(Value::as_str) else {
            return (
                FLX_ERR_INVALID_ARG,
                build_error_envelope_json(
                    ResponseCode::InvalidArgument,
                    MessageKey::ErrInvalidArgument,
                    params(&[("field", "method")]),
                    "missing JSON-RPC method field",
                ),
            );
        };

        let req = RpcRequest {
            jsonrpc: parsed
                .get("jsonrpc")
                .and_then(Value::as_str)
                .unwrap_or("2.0")
                .to_string(),
            id: parsed.get("id").cloned().unwrap_or_else(|| json!(1)),
            method: method.to_string(),
            params: parsed.get("params").cloned().unwrap_or_else(|| json!({})),
            token: parsed
                .get("token")
                .and_then(Value::as_str)
                .map(String::from),
            locale: parsed
                .get("locale")
                .and_then(Value::as_str)
                .map(String::from),
        };

        let Some(rt) = self.tokio_rt.as_ref() else {
            return (
                FLX_ERR_NOT_READY,
                build_error_envelope_json(
                    ResponseCode::InternalError,
                    MessageKey::ErrInvalidArgument,
                    params(&[("field", "engine")]),
                    "engine runtime has been shut down",
                ),
            );
        };
        let envelope = rt.block_on(dispatch_rpc_with_runtime(&self.runtime, &req));
        let status = map_response_code(envelope.code);
        let payload = serde_json::to_string(&envelope).unwrap_or_else(|_| "{}".to_string());
        (status, payload)
    }

    /// Start the real background packet pump for `tun_handle`.
    pub(crate) fn start_tunnel_pump(&self, tun_handle: isize, cfg_str: &str) -> i32 {
        let (cb_opt, user_data) = {
            let Ok(guard) = self.tunnel.lock() else {
                return FLX_ERR_INTERNAL;
            };
            if guard.running {
                return FLX_ERR_ALREADY_RUNNING;
            }
            (guard.protect_cb, guard.protect_user_data)
        };

        // Invoke registered platform socket-protection callback outside mutex to avoid deadlock.
        if let Some(cb) = cb_opt {
            let fd_i32 = i32::try_from(tun_handle).unwrap_or(-1);
            // SAFETY: `cb` and `user_data` were supplied by the host via
            // `flx_tunnel_set_protect_callback` and remain valid until cleared/destroyed.
            let protect_rc = unsafe { cb(fd_i32, user_data as *mut std::ffi::c_void) };
            if protect_rc != FLX_OK {
                return FLX_ERR_TUN_FAILED;
            }
            let protect_fn: flx_mesh::SocketProtectFn = std::sync::Arc::new(move |sock_fd: i32| {
                // SAFETY: `cb` and `user_data` stay valid until `stop_tunnel_pump` clears this hook.
                unsafe { cb(sock_fd, user_data as *mut std::ffi::c_void) == FLX_OK }
            });
            self.runtime.zero_vps_mesh.set_protect_fd(Some(protect_fn));
        } else {
            self.runtime.zero_vps_mesh.set_protect_fd(None);
        }

        let tokio_handle = self.tokio_rt.as_ref().map(|rt| rt.handle().clone());
        let pump = match TunFdPump::start(
            tun_handle,
            cfg_str,
            &self.runtime,
            cb_opt,
            user_data,
            tokio_handle,
        ) {
            Ok(p) => p,
            Err(code) => return code,
        };

        let Ok(mut guard) = self.tunnel.lock() else {
            pump.stop();
            return FLX_ERR_INTERNAL;
        };
        if guard.running {
            drop(guard);
            pump.stop();
            return FLX_ERR_ALREADY_RUNNING;
        }
        guard.running = true;
        guard.tun_handle = Some(tun_handle);
        guard.config_json = Some(cfg_str.to_string());
        guard.pump = Some(pump);
        self.runtime.kill_switch.set_tunnel_healthy(true);
        FLX_OK
    }

    /// Gracefully stop and join the background packet pump without holding the mutex.
    pub(crate) fn stop_tunnel_pump(&self) -> i32 {
        let pump = {
            let Ok(mut guard) = self.tunnel.lock() else {
                return FLX_ERR_INTERNAL;
            };
            if !guard.running {
                return FLX_ERR_NOT_READY;
            }
            guard.running = false;
            guard.tun_handle = None;
            guard.config_json = None;
            guard.pump.take()
        };
        if let Some(p) = pump {
            p.stop();
        }
        self.runtime.zero_vps_mesh.set_protect_fd(None);
        self.runtime.kill_switch.set_tunnel_healthy(false);
        FLX_OK
    }

    /// Read current live TUN pump stats if a pump is active (used by Rust tests & telemetry).
    pub fn tunnel_pump_stats(&self) -> Option<flx_capture::TunPumpStats> {
        let guard = self.tunnel.lock().ok()?;
        guard.pump.as_ref().map(TunFdPump::stats)
    }

    /// Gracefully stop tunnel and clean up embedded runtime resources prior to drop.
    pub(crate) fn shutdown(&mut self) {
        let pump = if let Ok(mut guard) = self.tunnel.lock() {
            guard.running = false;
            guard.tun_handle = None;
            guard.protect_cb = None;
            guard.protect_user_data = 0;
            guard.pump.take()
        } else {
            None
        };
        if let Some(p) = pump {
            p.stop();
        }
        self.runtime.zero_vps_mesh.set_protect_fd(None);
        self.runtime.kill_switch.set_tunnel_healthy(false);
        if let Some(rt) = self.tokio_rt.take() {
            rt.block_on(async {
                if let Some(svc) = self.runtime.nearby.lock().await.take() {
                    svc.shutdown().await;
                }
                let _ = self.runtime.zero_vps_mesh.stop_session().await;
                let _ = self.runtime.cp.shutdown_isolated_proxies().await;
                self.runtime.shutdown_mixed().await;
                self.runtime.transfer.shutdown().await;
            });
            rt.shutdown_timeout(Duration::from_millis(500));
        }
    }
}

impl Drop for FlxEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(crate) fn map_response_code(code: ResponseCode) -> i32 {
    match code {
        ResponseCode::Ok | ResponseCode::ApprovalRequired | ResponseCode::RollbackTriggered => {
            FLX_OK
        }
        ResponseCode::InvalidArgument => FLX_ERR_INVALID_ARG,
        ResponseCode::Unauthorized | ResponseCode::PinnedByAntiSelfLockout => FLX_ERR_UNAUTHORIZED,
        ResponseCode::Conflict => FLX_ERR_CONFLICT,
        ResponseCode::NotFound | ResponseCode::DaemonUnreachable | ResponseCode::InternalError => {
            FLX_ERR_RPC_FAILED
        }
    }
}

pub(crate) fn build_error_envelope_json(
    code: ResponseCode,
    message_key: MessageKey,
    msg_params: BTreeMap<String, String>,
    diagnostic: &str,
) -> String {
    let catalog = LocaleCatalog::new();
    let env = ResponseEnvelope::build(
        &catalog,
        "en",
        EnvelopeInput {
            ok: false,
            code,
            step_id: Some("ffi".to_string()),
            retryable: false,
            facts: json!({}),
            message_key,
            params: msg_params,
            next_action_key: Some(MessageKey::NextVerifyInputs),
            next_action_params: BTreeMap::new(),
            diagnostic: Some(diagnostic.to_string()),
        },
    );
    serde_json::to_string(&env).unwrap_or_else(|_| "{}".to_string())
}
