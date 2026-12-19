//! Cross-platform C11/C++ ABI boundary for `flx` (100% aligned with `packaging/ffi/flx_core.h`).
//!
//! Every exported `extern "C"` function catches panics via `std::panic::catch_unwind`,
//! validates NULL pointers and UTF-8 strings safely, and documents every `unsafe` block.

mod engine;
mod l1_summary;

use std::collections::HashSet;
use std::ffi::{CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::{Mutex, OnceLock};

/// Hard upper bound (1 MiB) for scanning incoming C strings across the FFI boundary.
pub const MAX_FFI_CSTR_BYTES: usize = 1024 * 1024;

use flx_i18n::{MessageKey, ResponseCode, params};

use crate::engine::build_error_envelope_json;
pub use crate::engine::{
    FLX_ERR_ALREADY_RUNNING, FLX_ERR_CONFLICT, FLX_ERR_INTERNAL, FLX_ERR_INVALID_ARG,
    FLX_ERR_NOT_READY, FLX_ERR_OUT_OF_MEMORY, FLX_ERR_RPC_FAILED, FLX_ERR_TUN_FAILED,
    FLX_ERR_UNAUTHORIZED, FLX_FFI_ABI_MAJOR, FLX_FFI_ABI_MINOR, FLX_FFI_ABI_PACKED,
    FLX_FFI_ABI_PATCH, FLX_OK, FlxEngine, ProtectFn,
};
use crate::l1_summary::build_l1_summary_json;
pub use crate::l1_summary::{
    ANTI_DPI_MORPH_MAX_OVERHEAD_PCT, CAPTURE_HAR_VERSION, FFI_L1_SUMMARY_SCHEMA_V1,
    MULTIPATH_ROAM_TARGET_MS, SCHEMA_SOVEREIGN_TUNNEL_V1, UTUN_SELF_HEAL_ROAM_TARGET_MS,
};

/// Cross-platform tunnel handle matching `typedef intptr_t flx_tun_handle_t;`.
pub type FlxTunHandle = isize;

/// Nullable platform socket-protection callback matching `flx_tunnel_protect_callback`.
pub type FlxTunnelProtectCallback = Option<ProtectFn>;

/// Owned UTF-8 JSON buffer matching `struct flx_json_buffer` in `packaging/ffi/flx_core.h`.
#[repr(C)]
#[derive(Debug)]
pub struct FlxJsonBuffer {
    pub data: *mut c_char,
    pub len: usize,
    pub status_code: i32,
}

fn live_ffi_strings() -> &'static Mutex<HashSet<usize>> {
    static LIVE_STRINGS: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
    LIVE_STRINGS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn alloc_c_string(payload: String) -> Option<(*mut c_char, usize)> {
    // Strip interior NUL bytes defensively so CString conversion never fails on UTF-8 JSON.
    let sanitized = if payload.as_bytes().contains(&0) {
        payload.replace('\0', "")
    } else {
        payload
    };
    let len = sanitized.len();
    let cs = CString::new(sanitized).ok()?;
    let raw = cs.into_raw();
    let mut guard = live_ffi_strings()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.insert(raw as usize);
    Some((raw, len))
}

fn alloc_json_buffer(status_code: i32, payload: String) -> FlxJsonBuffer {
    match alloc_c_string(payload) {
        Some((data, len)) => FlxJsonBuffer {
            data,
            len,
            status_code,
        },
        None => FlxJsonBuffer {
            data: ptr::null_mut(),
            len: 0,
            status_code: FLX_ERR_OUT_OF_MEMORY,
        },
    }
}

fn error_json_buffer(status_code: i32, field: &str, diag: &str) -> FlxJsonBuffer {
    let payload = build_error_envelope_json(
        ResponseCode::InvalidArgument,
        MessageKey::ErrInvalidArgument,
        params(&[("field", field)]),
        diag,
    );
    alloc_json_buffer(status_code, payload)
}

/// Borrow a NUL-terminated UTF-8 C string strictly for the duration of the FFI call,
/// bounded by `MAX_FFI_CSTR_BYTES` to prevent unbounded reads on unterminated pointers.
fn read_c_str<'a>(ptr: *const c_char) -> Result<&'a str, i32> {
    if ptr.is_null() {
        return Err(FLX_ERR_INVALID_ARG);
    }
    let mut len = 0usize;
    while len < MAX_FFI_CSTR_BYTES {
        // SAFETY: Caller contract in `flx_core.h` guarantees non-NULL `const char *` is readable
        // up to its NUL terminator; scanning terminates immediately at NUL or MAX_FFI_CSTR_BYTES.
        let byte = unsafe { *ptr.add(len) };
        if byte == 0 {
            // SAFETY: All `len` bytes preceding the NUL terminator were read within the buffer.
            let slice = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) };
            return std::str::from_utf8(slice).map_err(|_| FLX_ERR_INVALID_ARG);
        }
        len += 1;
    }
    Err(FLX_ERR_INVALID_ARG)
}

/// Returns the packed semantic ABI version (`FLX_FFI_ABI_PACKED`).
#[unsafe(no_mangle)]
pub extern "C" fn flx_abi_version() -> u32 {
    catch_unwind(|| FLX_FFI_ABI_PACKED).unwrap_or(0)
}

/// Allocates and initializes a new `flx_engine_t` from UTF-8 JSON config.
/// Returns NULL if `config_json` is invalid or initialization fails.
///
/// # Safety
/// If `config_json` is non-NULL, it must point to a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_engine_create(config_json: *const c_char) -> *mut FlxEngine {
    let result = catch_unwind(|| {
        let cfg_str = if config_json.is_null() {
            "{}"
        } else {
            match read_c_str(config_json) {
                Ok(s) => s,
                Err(_) => return ptr::null_mut(),
            }
        };
        match FlxEngine::from_config_json(cfg_str) {
            Ok(engine) => Box::into_raw(Box::new(engine)),
            Err(_) => ptr::null_mut(),
        }
    });
    result.unwrap_or(ptr::null_mut())
}

/// Stops any active tunnel and releases all memory owned by `engine`.
/// Passing NULL is a safe no-op.
///
/// # Safety
/// `engine` must either be NULL or a handle returned by `flx_engine_create` with no active concurrent callers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_engine_destroy(engine: *mut FlxEngine) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() {
            return;
        }
        // SAFETY: `engine` was created by `Box::into_raw` in `flx_engine_create`, is non-NULL,
        // and caller contract guarantees exclusive ownership with no concurrent calls remaining.
        let mut boxed = unsafe { Box::from_raw(engine) };
        boxed.shutdown();
        drop(boxed);
    }));
}

/// Registers (or clears when `cb == NULL`) the platform socket-protection callback.
///
/// # Safety
/// `engine` must be NULL or a valid handle returned by `flx_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_tunnel_set_protect_callback(
    engine: *mut FlxEngine,
    cb: FlxTunnelProtectCallback,
    user_data: *mut c_void,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() {
            return FLX_ERR_INVALID_ARG;
        }
        // SAFETY: `engine` is a valid non-NULL pointer created by `flx_engine_create` and alive
        // for the duration of this call; interior mutability is synchronized by `Mutex`.
        let eng = unsafe { &*engine };
        let Ok(mut guard) = eng.tunnel.lock() else {
            return FLX_ERR_INTERNAL;
        };
        guard.protect_cb = cb;
        guard.protect_user_data = if cb.is_some() { user_data as usize } else { 0 };
        FLX_OK
    }));
    result.unwrap_or(FLX_ERR_INTERNAL)
}

/// Starts packet tunneling using a platform-provided tunnel handle (`flx_tun_handle_t`).
///
/// # Safety
/// `engine` must be NULL or a valid handle; `config_json` must be NULL or a NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_tunnel_start_with_fd(
    engine: *mut FlxEngine,
    tun_handle: FlxTunHandle,
    config_json: *const c_char,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() || tun_handle < 0 {
            return FLX_ERR_INVALID_ARG;
        }
        let cfg_str = if config_json.is_null() {
            "{}"
        } else {
            match read_c_str(config_json) {
                Ok(s) => s,
                Err(code) => return code,
            }
        };
        if !cfg_str.trim().is_empty()
            && flx_core::parse_strict_json_str::<serde_json::Value>(cfg_str)
                .map(|v| !v.is_object())
                .unwrap_or(true)
        {
            return FLX_ERR_INVALID_ARG;
        }

        // SAFETY: `engine` is a valid non-NULL handle alive for this call; state is Mutex-guarded.
        let eng = unsafe { &*engine };
        let (cb_opt, user_data) = {
            let Ok(guard) = eng.tunnel.lock() else {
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
            let protect_rc = unsafe { cb(fd_i32, user_data as *mut c_void) };
            if protect_rc != FLX_OK {
                return FLX_ERR_TUN_FAILED;
            }
        }

        let Ok(mut guard) = eng.tunnel.lock() else {
            return FLX_ERR_INTERNAL;
        };
        if guard.running {
            return FLX_ERR_ALREADY_RUNNING;
        }
        guard.running = true;
        guard.tun_handle = Some(tun_handle);
        guard.config_json = Some(cfg_str.to_string());
        eng.runtime.kill_switch.set_tunnel_healthy(true);
        FLX_OK
    }));
    result.unwrap_or(FLX_ERR_INTERNAL)
}

/// Gracefully stops the active packet tunnel while keeping the engine alive.
///
/// # Safety
/// `engine` must be NULL or a valid handle returned by `flx_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_tunnel_stop(engine: *mut FlxEngine) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() {
            return FLX_ERR_INVALID_ARG;
        }
        // SAFETY: `engine` is a valid non-NULL handle alive for this call; state is Mutex-guarded.
        let eng = unsafe { &*engine };
        let Ok(mut guard) = eng.tunnel.lock() else {
            return FLX_ERR_INTERNAL;
        };
        if !guard.running {
            return FLX_ERR_NOT_READY;
        }
        guard.running = false;
        guard.tun_handle = None;
        guard.config_json = None;
        eng.runtime.kill_switch.set_tunnel_healthy(false);
        FLX_OK
    }));
    result.unwrap_or(FLX_ERR_INTERNAL)
}

/// Executes a JSON-RPC 2.0 request against `engine` and returns a Dual-Layer `ResponseEnvelope`.
///
/// # Safety
/// `engine` must be NULL or a valid handle; `rpc_request_json` must be NULL or a NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_engine_handle_rpc(
    engine: *mut FlxEngine,
    rpc_request_json: *const c_char,
) -> FlxJsonBuffer {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if engine.is_null() {
            return error_json_buffer(FLX_ERR_INVALID_ARG, "engine", "null flx_engine_t handle");
        }
        let raw = match read_c_str(rpc_request_json) {
            Ok(s) => s,
            Err(code) => {
                return error_json_buffer(
                    code,
                    "rpc_request_json",
                    "null, oversized, or invalid UTF-8 JSON-RPC request",
                );
            }
        };
        // SAFETY: `engine` is a valid non-NULL handle alive for this call; `FlxEngine` is thread-safe.
        let eng = unsafe { &*engine };
        let (status, payload) = eng.handle_rpc_str(raw);
        alloc_json_buffer(status, payload)
    }));
    result.unwrap_or_else(|_| {
        catch_unwind(|| {
            error_json_buffer(
                FLX_ERR_INTERNAL,
                "ffi",
                "internal panic caught at FFI boundary",
            )
        })
        .unwrap_or(FlxJsonBuffer {
            data: ptr::null_mut(),
            len: 0,
            status_code: FLX_ERR_INTERNAL,
        })
    })
}

/// Returns a heap-allocated NUL-terminated UTF-8 JSON summary describing L1 transport
/// capabilities (`protocol_ladder`, `pq_hybrid`, `l1_pipes`, `l1_observability`,
/// `multipath_dtn`, `capture_har`, `routing_5d`, `anti_dpi_morph`, `utun_self_heal`,
/// `nat_traversal`, `routing_modes`).
///
/// Caller MUST release the returned pointer via `flx_string_free`.
#[unsafe(no_mangle)]
pub extern "C" fn flx_ffi_l1_summary_json() -> *mut c_char {
    catch_unwind(|| {
        alloc_c_string(build_l1_summary_json())
            .map(|(ptr, _)| ptr)
            .unwrap_or(ptr::null_mut())
    })
    .unwrap_or(ptr::null_mut())
}

/// Releases a NUL-terminated UTF-8 string allocated by `flx_ffi`.
/// Passing NULL or an already-freed pointer is a safe no-op.
///
/// # Safety
/// `ptr` must be NULL or a pointer previously returned by `flx_ffi`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_string_free(ptr: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if ptr.is_null() {
            return;
        }
        let owned = {
            let mut guard = live_ffi_strings()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.remove(&(ptr as usize))
        };
        if !owned {
            return;
        }
        // SAFETY: `ptr` was recorded by `alloc_c_string` from `CString::into_raw` and atomically
        // removed from `LIVE_STRINGS` above, guaranteeing exclusive single-free ownership.
        unsafe {
            drop(CString::from_raw(ptr));
        }
    }));
}

/// Releases the owned `data` buffer inside `flx_json_buffer_t`.
///
/// # Safety
/// `buf.data` must be NULL or a pointer previously returned by `flx_engine_handle_rpc` and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn flx_json_buffer_free(buf: FlxJsonBuffer) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller contract guarantees `buf.data` is NULL or an unfreed `flx_ffi` string.
        unsafe {
            flx_string_free(buf.data);
        }
    }));
}
