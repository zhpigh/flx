//! Rust regression tests for `flx_ffi_l1_summary_json` C ABI contract & memory safety.

use std::ffi::CStr;
use std::ptr;

use flx_ffi::{
    ANTI_DPI_MORPH_MAX_OVERHEAD_PCT, CAPTURE_HAR_VERSION, FFI_L1_SUMMARY_SCHEMA_V1,
    FLX_FFI_ABI_PACKED, FLX_OK, FlxJsonBuffer, MULTIPATH_ROAM_TARGET_MS,
    SCHEMA_SOVEREIGN_TUNNEL_V1, UTUN_SELF_HEAL_ROAM_TARGET_MS, flx_ffi_l1_summary_json,
    flx_json_buffer_free, flx_string_free,
};
use serde_json::Value;

#[test]
fn l1_summary_json_parses_with_required_fields_and_utf8_integrity() {
    let raw_ptr = flx_ffi_l1_summary_json();
    assert!(!raw_ptr.is_null(), "flx_ffi_l1_summary_json returned NULL");

    // SAFETY: `raw_ptr` is a non-NULL NUL-terminated string allocated by `flx_ffi_l1_summary_json`.
    let cstr = unsafe { CStr::from_ptr(raw_ptr) };
    let text = cstr
        .to_str()
        .expect("flx_ffi_l1_summary_json must return valid UTF-8");
    assert!(!text.is_empty());
    assert!(!text.as_bytes().contains(&0));

    let v: Value = serde_json::from_str(text).expect("l1 summary must be valid JSON");
    assert_eq!(v["schema"].as_str(), Some(FFI_L1_SUMMARY_SCHEMA_V1));
    assert_eq!(
        v["abi_version"].as_u64(),
        Some(u64::from(FLX_FFI_ABI_PACKED))
    );

    // ProtocolLadder tiers and default first tier
    let ladder = &v["protocol_ladder"];
    let tiers: Vec<&str> = ladder["tiers"]
        .as_array()
        .expect("protocol_ladder.tiers must be an array")
        .iter()
        .map(|item| item.as_str().expect("tier must be string"))
        .collect();
    assert_eq!(
        tiers,
        vec![
            "quic_high_throughput",
            "stealth_tcp_utls",
            "covert_tunnel",
            "fallback"
        ]
    );
    assert_eq!(
        ladder["default_tier"].as_str(),
        Some("quic_high_throughput")
    );
    assert_eq!(ladder["strict_hold_supported"].as_bool(), Some(true));

    // Post-quantum hybrid capability (X25519+ML-KEM-768)
    let pq = &v["pq_hybrid"];
    assert_eq!(pq["enabled"].as_bool(), Some(true));
    assert_eq!(pq["suite"].as_str(), Some("hybrid_x25519_ml_kem_768"));
    assert_eq!(pq["label"].as_str(), Some("X25519+ML-KEM-768"));
    assert_eq!(pq["standard"].as_str(), Some("FIPS-203"));
    assert_eq!(pq["wire_key_share_bytes"].as_u64(), Some(1216));
    assert_eq!(pq["anti_downgrade"].as_bool(), Some(true));

    // Four L1 pipes (stream, transfer, sync, tunnel)
    let pipes = &v["l1_pipes"];
    for (name, expected_ver) in [
        ("stream", "sovereign.stream.v1"),
        ("transfer", "sovereign.transfer.v1"),
        ("sync", "sovereign.sync.v1"),
        ("tunnel", SCHEMA_SOVEREIGN_TUNNEL_V1),
    ] {
        let pipe = &pipes[name];
        assert_eq!(
            pipe["version"].as_str(),
            Some(expected_ver),
            "pipe {name} version mismatch"
        );
        let caps = pipe["capabilities"]
            .as_array()
            .expect("pipe capabilities must be array");
        assert!(
            !caps.is_empty(),
            "pipe {name} capabilities must not be empty"
        );
    }

    // Wave 83-85 capabilities: L1 observability, multipath DTN, and capture HAR privacy bypass
    let obs = &v["l1_observability"];
    assert_eq!(obs["active_tunnels"].as_bool(), Some(true));
    assert_eq!(obs["split_dns"].as_bool(), Some(true));
    assert_eq!(obs["zero_fake_0ms_probe"].as_bool(), Some(true));

    let dtn = &v["multipath_dtn"];
    assert_eq!(dtn["enabled"].as_bool(), Some(true));
    assert_eq!(
        dtn["roam_target_ms"].as_u64(),
        Some(u64::from(MULTIPATH_ROAM_TARGET_MS))
    );
    assert_eq!(dtn["bounded_outage_queue"].as_bool(), Some(true));

    let cap = &v["capture_har"];
    assert_eq!(cap["fail_closed_privacy_bypass"].as_bool(), Some(true));
    assert_eq!(cap["har_version"].as_str(), Some(CAPTURE_HAR_VERSION));

    // Wave 87-88 capabilities: 5D routing, anti-AI-DPI morphing, utun self-heal & NAT traversal
    let r5d = &v["routing_5d"];
    assert_eq!(r5d["mn_multi_exit"].as_bool(), Some(true));
    assert_eq!(r5d["geo_hot_reload"].as_bool(), Some(true));
    assert_eq!(r5d["magicdns_flx_isolated"].as_bool(), Some(true));

    let dpi = &v["anti_dpi_morph"];
    assert_eq!(dpi["enabled"].as_bool(), Some(true));
    assert_eq!(
        dpi["max_overhead_pct"].as_u64(),
        Some(u64::from(ANTI_DPI_MORPH_MAX_OVERHEAD_PCT))
    );

    let utun = &v["utun_self_heal"];
    assert_eq!(utun["anti_loopback_tcp_udp_quic"].as_bool(), Some(true));
    assert_eq!(
        utun["roam_target_ms"].as_u64(),
        Some(u64::from(UTUN_SELF_HEAL_ROAM_TARGET_MS))
    );

    let nat = &v["nat_traversal"];
    assert_eq!(nat["multi_stun"].as_bool(), Some(true));
    assert_eq!(nat["upnp_pcp"].as_bool(), Some(true));
    assert_eq!(nat["relay_zero_sec_p2p_upgrade"].as_bool(), Some(true));

    // Routing modes aligned with ["rule","global","direct"]
    let modes: Vec<&str> = v["routing_modes"]
        .as_array()
        .expect("routing_modes must be array")
        .iter()
        .map(|m| m.as_str().expect("mode must be string"))
        .collect();
    assert_eq!(modes, vec!["rule", "global", "direct"]);

    // SAFETY: `raw_ptr` was returned by `flx_ffi_l1_summary_json`.
    unsafe {
        flx_string_free(raw_ptr);
    }
}

#[test]
fn null_and_double_free_boundaries_are_safe() {
    // Repeated NULL frees must be safe no-ops.
    // SAFETY: Passing NULL is explicitly documented as a safe no-op.
    unsafe {
        flx_string_free(ptr::null_mut());
        flx_string_free(ptr::null_mut());
        flx_json_buffer_free(FlxJsonBuffer {
            data: ptr::null_mut(),
            len: 0,
            status_code: FLX_OK,
        });
    }

    // Allocate two independent summaries, verify equality, free first + double-free first,
    // verify second remains intact, then free second + double-free second.
    let p1 = flx_ffi_l1_summary_json();
    let p2 = flx_ffi_l1_summary_json();
    assert!(!p1.is_null() && !p2.is_null());
    assert_ne!(p1, p2);

    // SAFETY: Both pointers are live allocations from `flx_ffi_l1_summary_json`.
    let s1 = unsafe { CStr::from_ptr(p1) }
        .to_str()
        .expect("p1 UTF-8")
        .to_string();
    // SAFETY: `p1` is freed once; the immediate second call exercises the double-free guard.
    unsafe {
        flx_string_free(p1);
        flx_string_free(p1);
    }

    // SAFETY: `p2` has not been freed yet.
    let s2 = unsafe { CStr::from_ptr(p2) }
        .to_str()
        .expect("p2 UTF-8")
        .to_string();
    assert_eq!(s1, s2, "L1 summary JSON must be deterministic across calls");

    // SAFETY: `p2` is freed once; immediate second call exercises double-free guard.
    unsafe {
        flx_string_free(p2);
        flx_string_free(p2);
    }
}
