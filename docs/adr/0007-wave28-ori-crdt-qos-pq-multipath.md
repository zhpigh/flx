# ADR 0007: Wave 28 North-Star Sovereign Connectivity Closure (ori CRDT E2EE Sync, 4-Lane QoS WFQ, Hybrid PQ X25519+ML-KEM-768 & Multipath Zero-Drop Failover)

- **Status**: Accepted (Wave 28)
- **Scope**: `crates/flx-mesh/`, `crates/flx-proto/`, `contracts/ori-crdt-sync-vectors.json`, `docs/` (zero new external crates, Apache-2.0, `unsafe_code = "forbid"`, every `.rs <= 400` lines)

## Context

To close the five-plane sovereign connectivity foundation (`ori`, `emo`, `flx`, `mgo`, `sen`) with zero external crate bloat and zero-relay-plaintext security:
1. `ori` Phase 1/4 requires an entry-level CRDT synchronization channel across `clipboard_history`, `personal_lexicon`, and `sovereign_vault` with end-to-end encryption, replay protection, tenant isolation, 0ms human preemption over AI writes, and byte-exact cross-repo contract vectors.
2. `mgo` wireless HID/AV control and `sen` 1D-4D spatial projection streams require deterministic P99 latency isolation alongside full-speed `sovereign.transfer.v1` bulk transfers, without starving background transfers under sustained high-priority load.
3. Post-quantum resistance requires a real hybrid X25519 + ML-KEM-768 (FIPS 203) handshake with transcript binding and strict anti-downgrade defense, paired with millisecond zero-drop multipath failover (`> 150ms` primary timeout or consecutive packet loss) preserving session identity and monotonic sequence continuity.

## Architecture Decisions

### 1. Zero-Relay-Plaintext `ori` CRDT Sync (`crates/flx-mesh/src/ori_crdt_sync/`)
- **HLC + LWW-Element-Set (`hlc.rs`, `store.rs`)**: Deterministic total order `(physical_ms, logical, node_id)` with configurable clock-drift guard (`60_000 ms`). Covers `clipboard_history`, `personal_lexicon`, and `sovereign_vault`.
- **Mandatory Vault E2EE + `zeroize`**: `sovereign_vault` rejects `Utf8Text` plaintext (`ori_sync_vault_plaintext_forbidden`), requiring ChaCha20-Poly1305 `VaultCiphertext` bound to `(owner_actor, key, key_epoch)` with `VaultSecretBytes` automatically scrubbed on drop and via `.scrub()`.
- **Human-AI Dual Equal-Rights + 0ms Human Preemption**: Both `SyncActorRole::Human` and `SyncActorRole::Ai` can read/write; human `pause_ai_sync` blocks AI writes immediately (`ori_sync_human_paused`), and `revoke_entry` / human preemption breaks exact HLC ties in favor of human authority.
- **Wire Frame & Anti-Replay (`frame.rs`)**: `OriSyncFrame` (`ori.crdt.sync.v1`) binds `schema_version`, monotonic `epoch`, `seq`, pseudonymized `owner_tag = BLAKE3("ori.crdt.sync.v1:owner_tag", owner_actor)`, and `owner_actor` into both ChaCha20-Poly1305 AAD and keyed BLAKE3 MAC. `OriSyncChannel` enforces monotonic `epoch` (`ori_sync_stale_epoch`) and sliding `ReplayWindow` (`ori_sync_replay_detected`).
- **Authoritative Contract Vectors**: Exported at `contracts/ori-crdt-sync-vectors.json` and verified byte-for-byte in `crates/flx-mesh/tests/wave28_ori_crdt_sync_e2e.rs`.

### 2. Four-Lane Strict-Priority + Anti-Starvation WFQ QoS (`qos.rs`, `qos_lanes.rs`)
- Enforces strict lane precedence: `Signaling` > `ControlTunnel` (`mgo`) > `RealtimeAv` (`mgo` 60fps) > `SpatialSensor` (`sen` 1D-4D) > `BulkTransfer` (`sovereign.transfer.v1`).
- Separates `RealtimeAv` and `SpatialSensor` into independent bounded drop-oldest ring buffers so real-time streams never build bufferbloat.
- Adds anti-starvation WFQ burst/deficit credits (`FourLaneQosScheduler` + `QosPacketScheduler::with_anti_starvation_burst`) and built-in per-lane microsecond percentile telemetry (`p50_us`, `p95_us`, `p99_us`, `max_us`), verified under concurrent full-speed `sovereign.transfer.v1` loopback transfer and checked for zero drift against `contracts/transfer-contract-vectors.json`.

### 3. Pure-Rust FIPS 203 ML-KEM-768 + X25519 `HybridPqHandshake` (`crates/flx-proto/src/hybrid_pq/`)
- Implements self-contained Apache-2.0 FIPS 202 Keccak-f[1600] (`SHA3-256`, `SHA3-512`, `SHAKE128`, `SHAKE256`) and FIPS 203 ML-KEM-768 (`ek=1184B`, `dk=2400B`, `ct=1088B`, `ss=32B`) with Fujisaki-Okamoto implicit rejection behind the pluggable `MlKem768Provider` trait (`PureRustMlKem768` default).
- `HybridPqHandshake` combines real `x25519-dalek` ECDH (with contributory non-zero validation) and ML-KEM-768 via transcript-bound HKDF-BLAKE3 KDF (`HybridSessionKeys`), enforcing `HybridPqPolicy::RequireHybridPq` to reject any silent classical downgrade (`hybrid_pq_downgrade_detected`) or transcript tampering (`hybrid_pq_transcript_confirmation_failed`), with `zeroize` on all private state and session keys.

### 4. Zero-Drop Multipath Failover (`multipath.rs`, `multipath_transport.rs`)
- `MultipathSession` maintains active primary + hot-standby paths (`Wifi`, `Cellular5g`, `DirectUdp`, `RelayTcp`, `Ethernet`) and fails over in sub-millisecond time whenever primary unacked timeout exceeds `150ms` or consecutive packet loss hits threshold.
- Preserves exact `session_id` (directly composable with `HybridSessionKeys.session_id`), monotonic `seq` continuity, and automatic inflight retransmission on the promoted path; `MultipathReceiver` performs out-of-order reassembly and duplicate suppression with zero gaps.
