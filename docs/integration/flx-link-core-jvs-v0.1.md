# `flx-link-core` L1 Reuse & `jvs` Integration Contract (`v0.1`)

- **API Version**: `flx.link.core.v0.1`
- **Owner Layer**: L1 `flx` (Interconnect, Zero-Trust Channel, Encrypted Sync, Resumable Transfer, Multi-Circle Isolation)
- **Consumers**: `emo`, `mgo`, `ori`, `sen`, `jvs`
- **License**: Apache-2.0 (0 GPL, 0 UI dependencies, 0 new external crates)

---

## 1. Dual-Mode Reuse Topology (Zero Duplication)

| Mode | When Used | Entrypoint | Process/Memory Footprint |
|---|---|---|---|
| **Runtime UDS Reuse (Preferred)** | `flx` daemon is already running on host | `flx_daemon::link_core::LinkCoreClient` or `flxctl --json` / `flxctl mcp` | 0 duplicate daemons, shared sockets & mesh state |
| **Compile-Time Zero-UI Core** | Sibling app installed standalone (no live `flx` daemon) | `flx_mesh::link_core::{identity, channel, transfer, crdt_sync, circle}` | Pure Rust no-UI primitives, dead-code stripped by LTO |

---

## 2. UDS Socket Path & `0600` Capability Token Authentication

1. **Socket Discovery Order**:
   - `FLX_SOCKET` environment variable (explicit override)
   - macOS embedded app runtime path (when spawned by `flx.app`): `<app-runtime-dir>/flx.sock` (e.g. `~/Library/Application Support/flx/flx.sock`, kept `< 96` UTF-8 bytes)
   - Canonical per-user private `0700` default: `$XDG_RUNTIME_DIR/flx/flx.sock`, falling back to `$HOME/.flx/run/flx.sock` (mode `0600`; `/tmp/flx.sock` is intentionally refused fail-closed due to shared sticky/world-writable parent directory)
2. **Token Discovery & Permissions**:
   - `FLX_TOKEN` environment variable (trimmed non-empty string), or
   - `FLX_TOKEN_FILE` environment variable, or
   - Canonical per-user private `0700` default: `$XDG_RUNTIME_DIR/flx/flx.token`, falling back to `$HOME/.flx/run/flx.token`
   - **Hard security invariant**: token file MUST be a regular file opened with `O_NOFOLLOW | O_NONBLOCK` (`<= 4096` bytes, symlinks and FIFOs rejected) with Unix permissions `0600` (`mode & 0o7077 == 0`); `read_capability_token_0600` fails closed on looser or special permission bits.
3. **Wire Framing (Line-Delimited JSON-RPC 2.0 over UDS)**:
   ```json
   {"jsonrpc":"2.0","id":1,"method":"status","params":{},"token":"<capability-token>","locale":"en-US"}
   ```
   Every response returns the two-layer `ResponseEnvelope` inside `result`:
   - **Machine-stable layer** (assert ONLY these in code/tests): `ok`, `code`, `step_id`, `retryable`, `facts`, `active_locale`, `message_key`, `params`
   - **Human layer**: `message`, `next_action`, `diagnostic`

---

## 3. Health Probe & Fallback Contract

Send `status` with `{}`:

- **Reachable**: `ok == true` and `code == "OK"`. Read `facts.state_version` (monotonic `u64`), `facts.mode`, `facts.selected_outbound`, `facts.mixed_listen`, `facts.tun_capability`, `facts.dns_health`.
- **Unauthorized**: `code == "UNAUTHORIZED"` (token mismatch/expired — re-read `0600` token file once; do not bypass).
- **Daemon Not Running**: `code == "DAEMON_UNREACHABLE"` (`retryable == true`) — fall back cleanly to compile-time `flx_mesh::link_core` primitives or spawn `flxctl daemon`.

---

## 4. `sovereign.*` & L1 Contract Surface

| Capability / Schema | Authoritative Vector SSOT | Compile-Time Module (`flx_mesh::link_core`) | Live UDS RPC Methods |
|---|---|---|---|
| **Zero-Trust Channel / Mesh / Liquid** | `contracts/rpc-contract-vectors.json` | `identity::*`, `channel::*` (`PeerIdentity`, `ZeroConfigConnector`, `DerpRelayClient`, `MeshRelayServer`, `HybridPqHandshake`, `StreamRatchet`, `MultipathSession`, `FourLaneQosScheduler`, `PortExposureAcl`) | `status`, `mesh.status`, `mesh.peers`, `mesh.expose`, `mesh.disconnect`, `mesh.reconnect`, `mesh.forget`, `liquid.status`, `liquid.route`, `liquid.policy`, `pair.create`, `pair.inspect`, `pair.request`, `pair.pending`, `pair.approve`, `pair.reject`, `intent.connect`, `heal.run` |
| **`sovereign.transfer.v1`** | `contracts/transfer-contract-vectors.json` | `transfer::*` (`SovereignTransferServer`, `TransferManifest`, `ChunkBitmap`, `TransferPartReceiver`, `TransferQosArbiter`, `compute_blake3_root`, `send_sandbox_file`) | `transfer.offer`, `transfer.resume`, `transfer.web_share`, `transfer.status` |
| **`ori.crdt.sync.v1`** | `contracts/ori-crdt-sync-vectors.json` | `crdt_sync::*` (`OriSyncChannel`, `OriSyncFrame`, `OriSyncKey`, `OriCrdtStore`, `OriCrdtDelta`, `HlcClock`, `VaultCiphertext`) | Embedded E2EE wire frames over `flx` encrypted relay / P2P channel (zero relay plaintext) |
| **`CircleManager` Multi-Circle Isolation** | `crates/flx-mesh/src/circle/` | `circle::*` (`CircleManager`, `CircleRootKey`, `IsolationPolicy`, `VpnSharePolicy`, `BridgeRule`, `PERSONAL_CIRCLE_ID`) | `circle.list`, `circle.create`, `circle.toggle`, `circle.set_vpn_share`, `circle.add_bridge`, `group.list`, `group.upsert`, `group.toggle`, `group.delete`, `group.select_pool`, `route.active_exits` |
| **`sovereign.feedback.v1`** | `contracts/feedback-contract-vectors.json` | `flx_core::feedback::*` (`FeedbackSanitizer`, `build_feedback_preview`, `validate_submit_gate`, `write_local_bundle`, `CrashNoticeStore`, `FrictionRing`) | `feedback.preview`, `feedback.submit`, `feedback.crash_pending`, `feedback.crash_dismiss`, `feedback.report_friction` |

---

## 5. Rust SDK Calling Contract

```rust
use flx_daemon::link_core::{
    LinkCoreClient, SCHEMA_FEEDBACK_V1, SCHEMA_ORI_CRDT_SYNC_V1, SCHEMA_TRANSFER_V1,
    circle::CircleManager,
};

// 1. Runtime UDS discovery (preferred when flx daemon is running)
let client = LinkCoreClient::from_env(None)?;
let health = client.probe_health().await;
if health.reachable {
    let circles = client.circle_list().await;
    let route = client.liquid_route("github.com", "control_tunnel").await;
    let transfer = client.transfer_status(None).await;
} else {
    // 2. Standalone compile-time fallback (zero UI, zero duplicate daemon)
    let _mgr = CircleManager::default();
}
```

---

## 6. CLI & MCP Calling Contract

```bash
# Machine-stable JSON envelope over live 0600 UDS daemon (defaults to $XDG_RUNTIME_DIR/flx or ~/.flx/run)
flxctl --json status
flxctl --json mesh status
flxctl --json liquid route github.com --qos control_tunnel
flxctl --json feedback preview --kind bug --summary "route timeout"

# Native stdio JSON-RPC 2.0 MCP server (21 tools, binds live UDS or embedded fallback)
flxctl mcp
```

---

## 6.1 Generic Transparent TCP Tunnel Pipe (`tunnel.*`)

Pure byte-stream local `127.0.0.1:0` forwarder (zero L7 parsing, SSRF-guarded, `MAX_TUNNELS = 64`, TTL `1..=86400s`, default `3600s`; `untrusted_external` rejected fail-closed):
- **RPC**: `tunnel.open` (`target` or `target_host`+`target_port`, optional `via` / `via_outbound` / `via_circle` / `ttl_secs` / `owner_app`) -> returns `tunnel_id`, `listen_addr`, `expires_at`; `tunnel.list` -> returns active tunnels with `active_conns`, `bytes_tx`, `bytes_rx`; `tunnel.close` (`tunnel_id`) -> stops listener and drains active connections.
- **Rust SDK (`flx_daemon::link_core`)**: `open_tunnel(&client, host, port, via, ttl_secs, owner_app)`, `list_tunnels(&client)`, `close_tunnel(&client, tunnel_id)` (or methods on `LinkCoreClient`).
- **CLI**: `flxctl --json tunnel open --target host:port [--ttl 3600] [--via direct|...] [--app mgo]`, `flxctl --json tunnel list`, `flxctl --json tunnel close --id <id>`.

---

## 7. Security & Taint Guardrails (Non-Negotiable)

- **Actor Separation**: `actor_kind: "ai"` + `actor_id: "<id>"` is subject to Anti-Self-Lockout pins, 2PC dead-man's switch, ephemeral TTL overlays, and human preemption. Outbound feedback relay (`anonymous-relay`), local bundle export (`local-bundle`), and circle creation/mutation strictly require `Actor::Human`.
- **Taint Isolation**: Any request tagged `trust: "untrusted_external"` (optionally with `client_plane: "emo" | "mgo" | "ori" | "sen"`) is rejected fail-closed (`UNAUTHORIZED`) on mutating or sensitive read RPCs.
- **Explicit Consent Gate**: `feedback.submit` requires `user_consented: true` AND `redaction_verified: true`; default-deny on any unredacted secret, host, IP, URI, or local user path.
