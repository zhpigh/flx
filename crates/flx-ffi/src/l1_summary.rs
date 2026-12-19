//! Read-only L1 transport & capability summary builder for `flx-ffi` (pure safe Rust).

use flx_core::{KeyExchangeSuite, ProtocolTier, RoutingMode};
use flx_daemon::{
    SCHEMA_SOVEREIGN_STREAM_V1, SCHEMA_SOVEREIGN_SYNC_V1, SCHEMA_SOVEREIGN_TRANSFER_V1,
};
use serde_json::json;

use crate::engine::FLX_FFI_ABI_PACKED;

/// Stable wire schema identifier for `flx_ffi_l1_summary_json`.
pub const FFI_L1_SUMMARY_SCHEMA_V1: &str = "flx.ffi.l1_summary.v1";

/// Stable tunnel pipe protocol version identifier.
pub const SCHEMA_SOVEREIGN_TUNNEL_V1: &str = "sovereign.tunnel.v1";

/// Target Wi-Fi <-> cellular roaming handoff latency budget in milliseconds (Wave 84B/85A).
pub const MULTIPATH_ROAM_TARGET_MS: u32 = 300;

/// Supported sanitized HAR archive specification version (Wave 84A).
pub const CAPTURE_HAR_VERSION: &str = "1.2";

/// Maximum anti-AI-DPI traffic morphing bandwidth overhead percentage (Wave 87B).
pub const ANTI_DPI_MORPH_MAX_OVERHEAD_PCT: u32 = 15;

/// Target `utun` wake/roam self-heal recovery latency budget in milliseconds (Wave 88A).
pub const UTUN_SELF_HEAL_ROAM_TARGET_MS: u32 = MULTIPATH_ROAM_TARGET_MS;

/// Builds the deterministic compact UTF-8 JSON summary returned by `flx_ffi_l1_summary_json`.
pub(crate) fn build_l1_summary_json() -> String {
    let tiers: Vec<&'static str> = ProtocolTier::ALL.iter().map(|t| t.as_str()).collect();
    let default_tier = ProtocolTier::ALL[0].as_str();
    let pq = KeyExchangeSuite::HybridX25519MlKem768;

    let payload = json!({
        "schema": FFI_L1_SUMMARY_SCHEMA_V1,
        "abi_version": FLX_FFI_ABI_PACKED,
        "protocol_ladder": {
            "tiers": tiers,
            "default_tier": default_tier,
            "strict_hold_supported": true
        },
        "pq_hybrid": {
            "enabled": pq.is_post_quantum_hybrid(),
            "suite": pq.as_str(),
            "label": "X25519+ML-KEM-768",
            "standard": "FIPS-203",
            "wire_key_share_bytes": pq.wire_key_share_bytes(),
            "anti_downgrade": true
        },
        "l1_pipes": {
            "stream": {
                "version": SCHEMA_SOVEREIGN_STREAM_V1,
                "capabilities": ["fec_xor", "abr", "udp_probe", "wfq_lanes"]
            },
            "transfer": {
                "version": SCHEMA_SOVEREIGN_TRANSFER_V1,
                "capabilities": ["chunked_resume", "sha256_verify", "mac_auth", "web_share"]
            },
            "sync": {
                "version": SCHEMA_SOVEREIGN_SYNC_V1,
                "capabilities": ["opaque_ciphertext", "topic_outbox", "mac_auth", "ack_cursor"]
            },
            "tunnel": {
                "version": SCHEMA_SOVEREIGN_TUNNEL_V1,
                "capabilities": ["loopback_tcp", "multi_hop", "keepalive", "strict_hold"]
            }
        },
        "l1_observability": {
            "active_tunnels": true,
            "split_dns": true,
            "zero_fake_0ms_probe": true
        },
        "multipath_dtn": {
            "enabled": true,
            "roam_target_ms": MULTIPATH_ROAM_TARGET_MS,
            "bounded_outage_queue": true
        },
        "capture_har": {
            "fail_closed_privacy_bypass": true,
            "har_version": CAPTURE_HAR_VERSION
        },
        "routing_5d": {
            "mn_multi_exit": true,
            "geo_hot_reload": true,
            "magicdns_flx_isolated": true
        },
        "anti_dpi_morph": {
            "enabled": true,
            "max_overhead_pct": ANTI_DPI_MORPH_MAX_OVERHEAD_PCT
        },
        "utun_self_heal": {
            "anti_loopback_tcp_udp_quic": true,
            "roam_target_ms": UTUN_SELF_HEAL_ROAM_TARGET_MS
        },
        "nat_traversal": {
            "multi_stun": true,
            "upnp_pcp": true,
            "relay_zero_sec_p2p_upgrade": true
        },
        "routing_modes": [
            RoutingMode::Rule.as_str(),
            RoutingMode::Global.as_str(),
            RoutingMode::Direct.as_str()
        ]
    });

    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
}
