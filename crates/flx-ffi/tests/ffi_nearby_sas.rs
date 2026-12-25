//! Real C-ABI `flx-ffi` integration test for `mesh.nearby_discover` & `mesh.sas_code`.

use std::ffi::{CStr, CString};

use flx_ffi::{
    FLX_OK, FlxEngine, flx_engine_create, flx_engine_destroy, flx_engine_handle_rpc,
    flx_json_buffer_free,
};
use serde_json::{Value, json};

fn call_ffi_rpc(engine: *mut FlxEngine, method: &str, params: Value) -> (i32, Value) {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params,
        "locale": "en"
    })
    .to_string();
    let c_req = CString::new(payload).unwrap();
    // SAFETY: `engine` is live and `c_req` is a valid NUL-terminated UTF-8 string.
    let buf = unsafe { flx_engine_handle_rpc(engine, c_req.as_ptr()) };
    let status = buf.status_code;
    // SAFETY: `buf.data` is a valid NUL-terminated UTF-8 string owned by `buf`.
    let text = unsafe { CStr::from_ptr(buf.data).to_str().unwrap().to_string() };
    // SAFETY: `buf` was returned by `flx_engine_handle_rpc` and is freed once.
    unsafe { flx_json_buffer_free(buf) };
    (status, serde_json::from_str(&text).unwrap())
}

#[test]
fn ffi_engines_discover_each_other_and_match_sas() {
    let cfg = CString::new("{}").unwrap();
    // SAFETY: `cfg` is a valid NUL-terminated JSON object string.
    let eng_a = unsafe { flx_engine_create(cfg.as_ptr()) };
    // SAFETY: `cfg` is a valid NUL-terminated JSON object string.
    let eng_b = unsafe { flx_engine_create(cfg.as_ptr()) };
    assert!(!eng_a.is_null());
    assert!(!eng_b.is_null());

    let (st_a, boot_a) = call_ffi_rpc(
        eng_a,
        "mesh.nearby_discover",
        json!({ "bind_addr": "127.0.0.1:0", "scan_ms": 30 }),
    );
    let (st_b, boot_b) = call_ffi_rpc(
        eng_b,
        "mesh.nearby_discover",
        json!({ "bind_addr": "127.0.0.1:0", "scan_ms": 30 }),
    );
    assert_eq!(st_a, FLX_OK);
    assert_eq!(st_b, FLX_OK);

    let addr_b = boot_b["facts"]["listen_addr"].as_str().unwrap().to_string();
    let pub_a = boot_a["facts"]["local_pubkey_hex"]
        .as_str()
        .unwrap()
        .to_string();

    let (st_disc, disc_a) = call_ffi_rpc(
        eng_a,
        "mesh.nearby_discover",
        json!({ "targets": [addr_b], "scan_ms": 120 }),
    );
    assert_eq!(st_disc, FLX_OK);
    assert_eq!(disc_a["facts"]["count"], json!(1));
    let sas_a = disc_a["facts"]["devices"][0]["sas_code"]
        .as_str()
        .unwrap()
        .to_string();

    let (st_sas, sas_b) = call_ffi_rpc(eng_b, "mesh.sas_code", json!({ "peer_pubkey_hex": pub_a }));
    assert_eq!(st_sas, FLX_OK);
    assert_eq!(sas_b["facts"]["sas_code"].as_str().unwrap(), sas_a);

    // SAFETY: both handles were created by `flx_engine_create` and have no active callers.
    unsafe {
        flx_engine_destroy(eng_a);
        flx_engine_destroy(eng_b);
    }
}
