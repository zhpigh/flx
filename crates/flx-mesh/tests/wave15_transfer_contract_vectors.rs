//! Wave 15A Authoritative Cross-Repo Contract Vector Verification Gate (`flx` / `mgo` / `sen`).
//! Verifies `contracts/transfer-contract-vectors.json` byte-for-byte + RSI #06 Serialize-only guard.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use flx_mesh::{
    ALLOWED_CHUNK_SIZES_BYTES, ChunkBitmap, DEFAULT_CHUNK_SIZE_BYTES, MAX_CHUNK_SIZE_BYTES,
    MAX_STREAM_BUFFER_BYTES, MIN_CHUNK_SIZE_BYTES, SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier,
    TransferState, UntrustedTransferManifestDto, compute_blake3_root, encode_hex,
};
use serde_json::Value;

#[test]
fn wave15_authoritative_transfer_contract_vectors_byte_parity_and_rsi06() {
    let c0 = vec![0x11u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let c1 = vec![0x22u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let c2 = vec![0x33u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let h0 = *blake3::hash(&c0).as_bytes();
    let h1 = *blake3::hash(&c1).as_bytes();
    let h2 = *blake3::hash(&c2).as_bytes();
    let mut whole = blake3::Hasher::new();
    whole.update(&c0);
    whole.update(&c1);
    whole.update(&c2);
    let expected_file_b3 = encode_hex(whole.finalize().as_bytes());
    let expected_root_b3 = encode_hex(&compute_blake3_root(&[h0, h1, h2]));

    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/transfer-contract-vectors.json");
    let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();

    assert_eq!(v["schema_version"], SOVEREIGN_TRANSFER_SCHEMA_V1);
    assert_eq!(v["constants"]["min_chunk_size_bytes"], MIN_CHUNK_SIZE_BYTES);
    assert_eq!(
        v["constants"]["default_chunk_size_bytes"],
        DEFAULT_CHUNK_SIZE_BYTES
    );
    assert_eq!(v["constants"]["max_chunk_size_bytes"], MAX_CHUNK_SIZE_BYTES);
    assert_eq!(
        v["constants"]["max_stream_buffer_bytes"],
        MAX_STREAM_BUFFER_BYTES
    );
    let allowed: Vec<u32> = v["constants"]["allowed_chunk_sizes_bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_u64().unwrap() as u32)
        .collect();
    assert_eq!(allowed, ALLOWED_CHUNK_SIZES_BYTES);

    let seed = &v["deterministic_blake3_anchor"];
    let h0_hex = encode_hex(&h0);
    let h1_hex = encode_hex(&h1);
    let h2_hex = encode_hex(&h2);
    assert_eq!(
        seed["file_blake3"], expected_file_b3,
        "anchor mismatch: file={expected_file_b3} root={expected_root_b3} h0={h0_hex} h1={h1_hex} h2={h2_hex}"
    );
    assert_eq!(seed["blake3_root"], expected_root_b3);
    assert_eq!(seed["chunk_hashes_hex"][0], h0_hex);
    assert_eq!(seed["chunk_hashes_hex"][1], h1_hex);
    assert_eq!(seed["chunk_hashes_hex"][2], h2_hex);

    let carriers: Vec<Value> = TransferCarrier::ALL
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .collect();
    assert_eq!(
        v["enums"]["TransferCarrier"]["canonical_wire"],
        Value::Array(carriers)
    );
    for (alias, canon) in v["enums"]["TransferCarrier"]["accepted_aliases"]
        .as_object()
        .unwrap()
    {
        let parsed = TransferCarrier::parse(alias).unwrap();
        assert_eq!(parsed.as_str(), canon.as_str().unwrap());
    }
    let states: Vec<Value> = TransferState::ALL
        .iter()
        .map(|s| serde_json::to_value(s).unwrap())
        .collect();
    assert_eq!(
        v["enums"]["TransferState"]["canonical_wire"],
        Value::Array(states)
    );

    for bv in v["bitmap_vectors"].as_array().unwrap() {
        let count = bv["chunk_count"].as_u64().unwrap() as u32;
        let encoded = bv["chunk_bitmap"].as_str().unwrap();
        let bm = ChunkBitmap::from_base64url(encoded, count).unwrap();
        assert_eq!(bm.to_base64url(), encoded);
        let expected_missing: Vec<u32> = bv["missing_chunks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap() as u32)
            .collect();
        assert_eq!(bm.missing_chunks(), expected_missing);
    }

    for pv in v["positive_vectors"].as_array().unwrap() {
        let dto: UntrustedTransferManifestDto =
            serde_json::from_value(pv["manifest"].clone()).unwrap();
        let manifest = dto.into_validated_manifest(None).unwrap();
        assert_eq!(manifest.schema_version, SOVEREIGN_TRANSFER_SCHEMA_V1);
        assert_eq!(
            manifest.carrier.as_str(),
            pv["expected_carrier"].as_str().unwrap()
        );
        assert_eq!(
            manifest.qos_class.as_str(),
            pv["expected_qos_class"].as_str().unwrap()
        );
        let expected_missing: Vec<u32> = pv["expected_missing_chunks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap() as u32)
            .collect();
        assert_eq!(manifest.chunk_bitmap.missing_chunks(), expected_missing);
    }

    let mut existing = HashSet::new();
    existing.insert("01946a1c-8f2a-7b3d-9c01-2f4e8a1b3c5d".to_string());
    for nv in v["negative_vectors"].as_array().unwrap() {
        let name = nv["name"].as_str().unwrap();
        let expected_code = nv["expected_error_code"].as_str().unwrap();
        let dto: UntrustedTransferManifestDto =
            serde_json::from_value(nv["manifest"].clone()).unwrap();
        let err = dto
            .into_validated_manifest(Some(&existing))
            .expect_err(&format!("negative vector '{name}' must be rejected"));
        assert_eq!(
            err.error_code(),
            expected_code,
            "negative vector '{name}' error code mismatch"
        );
    }

    // RSI #06 static source guard: authoritative transfer structs MUST derive Serialize ONLY
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for (rel, tys) in [
        (
            "src/transfer/contract.rs",
            &[
                "pub enum TransferCarrier",
                "pub enum TransferState",
                "pub struct TransferFileEntry",
                "pub struct TransferManifest",
                "pub struct TransferResumePlan",
                "pub struct TransferStatusView",
            ][..],
        ),
        (
            "src/transfer/engine.rs",
            &["pub struct SovereignTransferReceipt"][..],
        ),
        ("src/discovery.rs", &["pub struct DiscoveredLanPeer"][..]),
    ] {
        let src = fs::read_to_string(manifest_dir.join(rel)).unwrap();
        let lines: Vec<&str> = src.lines().collect();
        for ty in tys {
            let idx = lines.iter().position(|l| l.contains(ty)).unwrap();
            assert!(
                !lines[idx.saturating_sub(4)..idx]
                    .iter()
                    .any(|l| l.contains("Deserialize")),
                "RSI #06 violation: {ty} in {rel} must not derive Deserialize"
            );
        }
    }
}
