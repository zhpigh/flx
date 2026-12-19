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
| **Zero-Trust Channel / Mesh / Liquid** | `contracts/rpc-contract-vectors.json` | `identity::*`, `channel::*` (`PeerIdentity`, `ZeroConfigConnector`, `DerpRelayClient`, `MeshRelayServer`, `HybridPqHandshake`, `StreamRatchet`, `MultipathSession`, `FourLaneQosScheduler`, `PortExposureAcl`) | `status`, `mesh.status`, `mesh.peers`, `mesh.expose`, `mesh.disconnect`, `mesh.reconnect`, `mesh.forget`, `mesh.path_status`, `mesh.path_probe`, `liquid.status`, `liquid.route`, `liquid.policy`, `pair.create`, `pair.inspect`, `pair.request`, `pair.pending`, `pair.approve`, `pair.reject`, `intent.connect`, `heal.run` |
| **`sovereign.transfer.v1`** | `contracts/transfer-contract-vectors.json` & `crates/flx-daemon/src/transfer_pipe/` | `transfer::*` (`SovereignTransferServer`, `TransferManifest`, `ChunkBitmap`, `TransferPartReceiver`, `TransferQosArbiter`, `compute_blake3_root`, `send_sandbox_file`) & `flx_daemon::link_core::{transfer_offer, transfer_accept, transfer_chunk, transfer_status, transfer_list, transfer_cancel}` | `transfer.offer`, `transfer.accept`, `transfer.chunk`, `transfer.resume`, `transfer.web_share`, `transfer.status`, `transfer.list`, `transfer.cancel` |
| **`sovereign.sync.v1`** | `crates/flx-daemon/src/sync_pipe/` | `flx_daemon::link_core::{sync_send, sync_recv, sync_ack, sync_status}` (over `CircleManager`, `OriSyncChannel`, `ReplayWindow`) | `sync.send`, `sync.recv`, `sync.ack`, `sync.status` |
| **`ori.crdt.sync.v1`** | `contracts/ori-crdt-sync-vectors.json` | `crdt_sync::*` (`OriSyncChannel`, `OriSyncFrame`, `OriSyncKey`, `OriCrdtStore`, `OriCrdtDelta`, `HlcClock`, `VaultCiphertext`) | Embedded E2EE wire frames over `flx` encrypted relay / P2P channel (zero relay plaintext) |
| **`CircleManager` Multi-Circle Isolation** | `crates/flx-mesh/src/circle/` | `circle::*` (`CircleManager`, `CircleExitFailover`, `CircleRootKey`, `IsolationPolicy`, `VpnSharePolicy`, `BridgeRule`, `PERSONAL_CIRCLE_ID`) | `circle.list`, `circle.create`, `circle.toggle`, `circle.set_vpn_share`, `circle.add_bridge`, `circle.exit_failover`, `group.list`, `group.upsert`, `group.toggle`, `group.delete`, `group.select_pool`, `route.active_exits` |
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

# Native stdio JSON-RPC 2.0 MCP server (22 tools, binds live UDS or embedded fallback)
flxctl mcp
```

---

## 6.1 Generic Transparent TCP Tunnel Pipe (`tunnel.*`)

Pure byte-stream local `127.0.0.1:0` forwarder (zero L7 parsing, SSRF-guarded, `MAX_TUNNELS = 64`, TTL `1..=86400s`, default `3600s`; `untrusted_external` rejected fail-closed):
- **RPC**: `tunnel.open` (`target` or `target_host`+`target_port`, optional `via` / `via_outbound` / `via_circle` / `ttl_secs` / `owner_app` / `qos_class` (`database_long_lived` | `object_stream` | `control_tunnel` | `interactive` | `bulk`, default `control_tunnel`) / `keepalive_secs` (`5..=300`, `database_long_lived` default `30`, enables kernel `SO_KEEPALIVE` on listener & outbound TCP sockets) / `max_idle_secs` (`30..=86400`, `database_long_lived` default `3600`, automatically closes & reaps zero-conn tunnels once `now_ms - last_activity_ms >= max_idle_secs * 1000`) / `reuse_key` (fresh-handle dedup slug; validates unexpired, non-idle, and live listener before reuse) / `via_hops` (bounded jump chain, max `MAX_TUNNEL_HOPS = 4`, optional `socks5://` or `http://` prefix; dials and chains real RFC 1928 SOCKS5 / HTTP CONNECT tunnels across every hop with zero L7 payload parsing after tunnel setup, and validates every hop against full SSRF/non-canonical IPv4/NAT64/`.local`/cross-circle `*.flx`/`peer.online`/cycle rules with loopback hops forbidden)) -> returns `tunnel_id`, `listen_addr`, `qos_class`, `keepalive_secs`, `max_idle_secs`, `via_hops`, `reused`, `last_activity_ms`, `expires_at`; `tunnel.list` -> reaps stale/idle tunnels and returns `count`, `idle_reaped`, and active tunnels with `qos_class`, `keepalive_secs`, `via_hops`, `reused`, `active_conns`, `bytes_tx`, `bytes_rx`, `last_activity_ms`; `tunnel.close` (`tunnel_id`) -> stops listener and drains active connections.
- **Rust SDK (`flx_daemon::link_core`)**: `open_tunnel(&client, host, port, via, ttl_secs, owner_app)`, `open_tunnel_with(&client, &TunnelOpenParams { .. })`, `list_tunnels(&client)`, `close_tunnel(&client, tunnel_id)` (or methods on `LinkCoreClient`).
- **CLI**: `flxctl --json tunnel open --target host:port [--ttl 3600] [--via direct|...] [--qos database_long_lived] [--keepalive-secs 30] [--max-idle-secs 3600] [--reuse-key db-prod] [--via-hop hop1:22 --via-hop hop2:22] [--app sen]`, `flxctl --json tunnel list`, `flxctl --json tunnel close --id <id>`.

---

## 6.2 P2P Opaque Encrypted Sync Payload Pipe (`sync.*` / `sovereign.sync.v1`)

L1-only opaque ciphertext delivery pipe for sibling planes (`emo.people.v1`, `ori.clipboard.v1`, `ori.lexicon.v1`, `ori.vault.v1`). **`flx` NEVER decrypts, parses, or logs business payloads** (`ciphertext_b64` is strictly redacted in `Debug` and excluded from audit logs).

### Hard Limits & Security Invariants

| Limit / Guardrail | Value / Rule |
|---|---|
| `topic` slug | Strict lowercase `a-z0-9._-`, len `1..=64`, starts/ends with `a-z0-9`, no `..` |
| `MAX_TOPICS` | `64` distinct `(circle_id, topic)` namespaces |
| `ciphertext_b64` decoded cap | `1..=524_288` bytes (`512 KiB`), strict RFC 4648 base64 with canonical padding |
| `ttl_sec` | Default `3600`, hard range `1..=86_400`; inbound `expires_at_ms` clamped to `now_ms + MAX_SYNC_TTL_SECS * 1000` |
| `MAX_PENDING_PER_TOPIC` | `512` (bounded outbox and inbox independently; expired entries auto-purged) |
| `limit` (`sync.recv`) | Default `32`, hard range `1..=128` |
| `msg_ids` (`sync.ack`) | Max `128` IDs per call; `up_to_seq` and/or `msg_ids` required |
| Isolation & Auth | `0600` UDS token, `deny_unknown`, `trim`, `CircleManager` hard isolation, mandatory circle MAC binding `(circle_id, topic, sender_peer_id, msg_id, ciphertext_b64, epoch, wire_seq, expires_at_ms)` signed with local sovereign `peer_id` (fail-closed if missing/tampered), `peer.online`, peer revocation purges outbox targets, unacknowledged inbox envelopes & replay windows, stale-`epoch` rejection, `untrusted_external` rejected fail-closed (`UNAUTHORIZED`) |

### Exact JSON-RPC 2.0 Request / Response Contract (`facts` payload inside `ResponseEnvelope`)

1. **`sync.send`**
   - **Request `params`**:
     ```json
     {
       "topic": "emo.people.v1",
       "circle_id": "personal",
       "target_peer_id": "*",
       "msg_id": "msg-2026-0001",
       "ciphertext_b64": "<strict RFC 4648 base64, <= 512 KiB decoded>",
       "ttl_sec": 3600,
       "require_online": false
     }
     ```
     (`circle_id` defaults to `"personal"`; `target_peer_id` defaults to `"*"` broadcast to online non-revoked circle peers; `ttl_sec` defaults to `3600`; `require_online` defaults to `false`).
   - **Response `facts`** (`code == "OK"`):
     ```json
     {
       "state_version": 42,
       "schema_version": "sovereign.sync.v1",
       "topic": "emo.people.v1",
       "circle_id": "personal",
       "msg_id": "msg-2026-0001",
       "epoch": 1,
       "queued_peers": ["peer-macbook", "peer-iphone"],
       "expires_at_ms": 1797555946000,
       "deduplicated": false,
       "ciphertext_bytes": 1024
     }
     ```
     Repeated sends with the same `(circle_id, topic, msg_id)` while unexpired are idempotent (`deduplicated: true`) and do not duplicate outbox entries.

2. **`sync.recv`**
   - **Request `params`**:
     ```json
     {
       "topic": "ori.clipboard.v1",
       "circle_id": "personal",
       "cursor": 0,
       "limit": 32,
       "peer_id": "peer-iphone"
     }
     ```
     (`circle_id`, `cursor`, `limit`, `peer_id` are all optional).
   - **Response `facts`** (`code == "OK"`):
     ```json
     {
       "state_version": 42,
       "schema_version": "sovereign.sync.v1",
       "topic": "ori.clipboard.v1",
       "circle_id": "personal",
       "count": 1,
       "envelopes": [
         {
           "msg_id": "clip-001",
           "seq": 1,
           "topic": "ori.clipboard.v1",
           "circle_id": "personal",
           "sender_peer_id": "peer-iphone",
           "epoch": 1,
           "ciphertext_b64": "<verbatim opaque base64>",
           "received_at_ms": 1797552346000,
           "expires_at_ms": 1797555946000
         }
       ],
       "next_cursor": 1,
       "has_more": false
     }
     ```

3. **`sync.ack`**
   - **Request `params`**:
     ```json
     {
       "topic": "ori.clipboard.v1",
       "circle_id": "personal",
       "up_to_seq": 1,
       "msg_ids": ["clip-001"]
     }
     ```
   - **Response `facts`** (`code == "OK"`):
     ```json
     {
       "state_version": 43,
       "topic": "ori.clipboard.v1",
       "circle_id": "personal",
       "acked_count": 1,
       "remaining_inbox": 0
     }
     ```
     Idempotent: re-acknowledging returns `acked_count: 0` while preserving `msg_id` replay protection.

4. **`sync.status`**
   - **Request `params`**: `{}` or `{ "topic": "emo.people.v1", "circle_id": "personal" }`
   - **Response `facts`** (`code == "OK"`):
     ```json
     {
       "state_version": 43,
       "schema_version": "sovereign.sync.v1",
       "sync_epoch": 1,
       "active_peers": 2,
       "revoked_peers_count": 0,
       "topic_count": 2,
       "total_outbox": 1,
       "total_inbox": 0,
       "total_dropped": 0,
       "total_expired": 0,
       "total_dedup": 1,
       "topics": [
         {
           "topic": "emo.people.v1",
           "circle_id": "personal",
           "outbox_depth": 1,
           "inbox_depth": 0,
           "next_seq": 0,
           "dropped_count": 0,
           "expired_count": 0,
           "dedup_count": 1
         }
       ]
     }
     ```

### Machine-Stable Error Codes (`code`)

- `INVALID_ARGUMENT`: malformed `topic`/`circle_id`/`msg_id`/`peer_id`, unknown JSON field (`deny_unknown`), invalid or non-canonical base64, empty or `> 512 KiB` decoded `ciphertext_b64`, out-of-range `ttl_sec`/`limit`, or `sync.ack` missing both `up_to_seq` and `msg_ids`.
- `UNAUTHORIZED`: `trust == "untrusted_external"`, revoked peer, cross-circle peer mismatch, stale `epoch < sync_epoch`, or invalid circle MAC.
- `NOT_FOUND`: `circle_id` does not exist.
- `CONFLICT`: circle disabled, target peer offline when `require_online: true`, `MAX_TOPICS (64)` reached, `MAX_PENDING_PER_TOPIC (512)` queue full, duplicate `msg_id` replay on ingest, or expired envelope.

### Rust SDK & CLI

- **Rust SDK (`flx_daemon::link_core`)**: `sync_send(&client, &SyncSendParams { .. })`, `sync_recv(&client, &SyncRecvParams { .. })`, `sync_ack(&client, &SyncAckParams { .. })`, `sync_status(&client, Some("emo.people.v1"))` (also available as methods on `LinkCoreClient`).
- **CLI** (prefer `--ciphertext-file` or `stdin` to keep large ciphertexts out of argv):
  ```bash
  flxctl --json sync send --topic emo.people.v1 --msg-id m1 --ciphertext-file ./cipher.b64 [--circle personal] [--peer "*"] [--ttl 3600]
  cat ./cipher.bin | flxctl --json sync send --topic ori.clipboard.v1 --msg-id c1 --stdin --raw
  flxctl --json sync recv --topic emo.people.v1 --cursor 0 --limit 32
  flxctl --json sync ack --topic emo.people.v1 --up-to-seq 1
  flxctl --json sync status --topic emo.people.v1
  ```

---

## 6.3 Live Connection & Rule-Hit Diagnostics (`conn.*`)

Bounded real-time connection & rule-hit tracker wired into transparent tunnels, isolated proxies, and mixed inbound. Every active connection carries a real `watch` cancellation token (closing aborts the live stream and transitions the record into a bounded closed history ring).

### Hard Limits & Security Invariants

| Limit / Guardrail | Value / Rule |
|---|---|
| `MAX_ACTIVE_CONNS` | `512` concurrent active tracked connections (fail-closed `CONFLICT` at capacity) |
| `MAX_HISTORY_CONNS` | `1024` closed connection history ring buffer (FIFO eviction of oldest closed record) |
| `host` | Rejects control characters / CRLF / invisible chars on registration; bounded to `<= 255` UTF-8 bytes |
| `limit` (`conn.list`) | Default `100`, hard range `1..=512` |
| Auth & Parsing | `0600` UDS capability token, `deny_unknown`, strict `trim`/whitelists, `untrusted_external` rejected (`UNAUTHORIZED`), mutations audited |

### RPC Contract (`facts` inside `ResponseEnvelope`)

1. **`conn.list`**: optional `{ "state": "active"|"closed"|"all", "outbound", "circle_id", "rule_type", "query", "limit" }` (defaults: `state = "active"`, `limit = 100`). Returns `state`, `count`, `total_matched`, `active_count`, `closed_history_count`, and `connections[]` containing `id`, `network` (`tcp`|`udp`), `host`, `port`, `rule_type`, `rule_payload`, optional `group`, `outbound`, optional `circle_id`, `state`, `upload_bytes`, `download_bytes`, `started_at_ms`, optional `closed_at_ms`, `duration_ms`.
2. **`conn.close`**: `{ "id": "<conn-id>", "reason"?: "<str>" }` -> aborts the active connection via its cancel token and returns `{ "id", "closed": bool, "cancelled": bool }`.
3. **`conn.close_all`**: optional `{ "outbound", "circle_id", "rule_type", "reason" }` -> cancels every matching active connection (or all when omitted) and returns `{ "closed_count", "closed_ids", "remaining_active" }`.
4. **`conn.stats`**: `{}` -> returns `active_count`, `closed_history_count`, `max_active_conns`, `max_history_conns`, `total_opened`, `total_closed`, `total_upload_bytes`, `total_download_bytes`, and `by_outbound` (`{ active_count, closed_count, total_count, upload_bytes, download_bytes }`).

### Error Codes, Rust SDK & CLI

- **Error codes**: `INVALID_ARGUMENT` (unknown fields, malformed `id`/`circle_id`/control chars, invalid `state` or `limit`), `UNAUTHORIZED` (`untrusted_external`), `CONFLICT` (active connection cap `512` reached).
- **Rust SDK (`flx_daemon::link_core`)**: `conn_list`, `conn_close`, `conn_close_all`, `conn_stats` (and methods on `LinkCoreClient`).
- **CLI**: `flxctl --json conn list [--state active|closed|all] [--outbound <name>] [--circle <id>] [--rule-type <type>] [--query <substr>] [--limit <n>]`, `flxctl --json conn close --id <id>`, `flxctl --json conn close-all [--outbound <name>] [--circle <id>] [--rule-type <type>]`, `flxctl --json conn stats`.

---

## 6.4 Multi-Circle & Proxy Seamless Roaming Recovery (`network.roam` / `network.roam_status`)

Pure daemon-internal roaming state machine and injectable recovery trigger for link switches and sleep/wake cycles (**never mutates host OS network settings**). `mesh.roam` is accepted as an alias for `network.roam`.

### RPC Contract & Invariants

1. **`network.roam`** (alias `mesh.roam`):
   - **Request `params`** (`deny_unknown` enforced):
     - `reason`: optional whitelist `"interface_change" | "wake" | "manual"` (default `"manual"`)
     - `circle_id`: optional existing circle slug (validated fail-closed `NOT_FOUND`; strictly isolates close/refresh to that circle without cross-circle contamination)
     - `close_stale_conns`: optional bool (default `true`)
     - `probe_timeout_ms`: optional integer `100..=10000` (default `1500`)
   - **Behavior**: closes stale active connections & tunnels (scoped to `circle_id` or global), flushes global session/DNS caches on global roam, gently clears long `ProtocolLadder` backoff cooldowns while **strictly preserving `StrictHold` exit-pool boundaries**, refreshes active circle probe timestamps and triggers non-blocking mesh reconnects while skipping revoked/offline peers, and protects against burst storms via atomic `roam_epoch` + execution lock + `500 ms` automatic debounce for duplicate `(reason, circle_id)` events (`manual` is never debounced).
   - **Response `facts`**: `debounced`, `roam_epoch`, `roam_count`, `reason`, `circle_id`, `close_stale_conns`, `probe_timeout_ms`, `closed_conns`, `closed_tunnels`, `refreshed_circles`, `refreshed_peers`, `skipped_revoked_peers`, `ladder_reset`, `ladder_scopes_refreshed`, `cleared_sessions`, `cleared_dns_entries`, `last_roam_at_ms`.
2. **`network.roam_status`**: `{}` (read-only) -> returns `roam_epoch`, `roam_count`, `suppressed_debounces`, `in_flight`, `last_roam_at_ms`, `last_reason`, `last_circle_id`, `closed_conns`, `closed_tunnels`, `refreshed_circles`, `refreshed_peers`, `skipped_revoked_peers`, `ladder_reset`, `ladder_scopes_refreshed`, `circle_probe_timestamps_ms`.
- **Error codes**: `INVALID_ARGUMENT` (non-whitelisted `reason`, out-of-range `probe_timeout_ms`, malformed `circle_id`, unknown fields), `NOT_FOUND` (`circle_id` does not exist), `UNAUTHORIZED` (`untrusted_external`).
- **Rust SDK (`flx_daemon::link_core`)**: `network_roam(&client, &NetworkRoamParams { .. })`, `network_roam_status(&client)` (and methods on `LinkCoreClient`).
- **CLI**: `flxctl --json roam [--reason interface_change|wake|manual] [--circle <id>] [--no-close-stale-conns] [--probe-timeout-ms 1500]`, `flxctl --json roam status`, `flxctl --json network roam ...`, `flxctl --json network status`.

---

## 6.5 Resumable Chunked Byte-Stream Transfer Pipe (`transfer.*` / `sovereign.transfer.v1`)

Pure L1 generic byte-stream chunked transfer pipe with out-of-order concurrent writes, `ChunkBitmap` resume ranges, `0600` `.flx-part.<transfer_id>.<pid>` staging, whole-file SHA-256 verification before atomic publication, and zero business-layer payload parsing (backwards compatible with legacy Wave 15A manifest/sandbox `transfer.offer`, `transfer.resume`, `transfer.web_share`, and summary `transfer.status`).

### Hard Limits & Security Invariants

| Limit / Guardrail | Value / Rule |
|---|---|
| `MAX_ACTIVE_TRANSFERS` / `MAX_HISTORY_TRANSFERS` | `32` active (`offered`/`active`), `128` terminal history ring (`completed`/`canceled`/`failed`/`expired`) |
| `MAX_TRANSFER_FILE_BYTES` | `1 GiB` (`1_073_741_824` bytes); `total_bytes >= 1` |
| `chunk_size` / `MAX_CHUNKS_PER_TRANSFER` | `64 B..=512 KiB` (default `256 KiB`), max `16_384` chunks per transfer, bounded concurrent in-flight chunks per session (`8` default `bulk`, `16` for `qos_class = object_stream`) |
| `ttl_secs` / `expires_at_ms` | Default `3600s`, range `1..=86_400s`; inbound `expires_at_ms` clamped to `now_ms + 86_400_000` |
| Path & Temp File Safety | Sender `source_path` opened with `O_NOFOLLOW \| O_NONBLOCK` + regular-file `fstat`; receiver `dest_dir` must be an existing non-symlink directory; remote `file_name` restricted to a single safe basename (rejects `/`, `\`, `..`, `.`, NUL/control/BiDi, `:`, Windows reserved names, `.flx-part.*`); `.flx-part.<transfer_id>.<pid>` created `0600` + `O_NOFOLLOW`; atomic no-clobber publication unless `overwrite: true`; `.flx-part.*` cleaned on cancel/failure/expiry/revocation |
| Circle Auth & MAC | `0600` UDS token, `deny_unknown`, `untrusted_external` rejected (`UNAUTHORIZED`), `CircleManager` hard isolation, `peer.online` check, `revoke_peer`/`mesh.forget` cancels active sessions & unlinks `.flx-part.*`, mandatory domain-separated `circle_mac` signed with real `local_peer_id` binding `(circle_id, transfer_id, sender_peer_id, chunk_index, offset, len, chunk_sha256, expires_at_ms)` |

### RPC Contract (`facts` inside `ResponseEnvelope`)

1. **`transfer.offer`** (pipe mode): `{ "peer_id", "circle_id"?, "source_path"? | ("file_name", "total_bytes", "file_sha256"), "chunk_size"?, "qos_class"? ("bulk" default | "object_stream" | ...), "ttl_secs"?, "expires_at_ms"?, "transfer_id"?, "sender_peer_id"?, "circle_mac"? }` -> returns `transfer_id`, `circle_id`, `peer_id`, `sender_peer_id`, `file_name`, `total_bytes`, `chunk_size`, `total_chunks`, `qos_class`, `max_inflight_chunks` (`8` default, `16` for `object_stream`), `file_sha256`, `state: "offered"`, `expires_at_ms`, `circle_mac`, `chunk_bitmap`, `missing_ranges`.
2. **`transfer.accept`**: `{ "transfer_id", "dest_dir", "overwrite"?, "circle_mac"? }` -> verifies offer `circle_mac` & `dest_dir`, creates `0600` `.flx-part.<transfer_id>.<pid>` (or idempotently resumes an active transfer with `resumed: true`), returns `state: "active"`, `chunk_bitmap`, `missing_ranges`.
3. **`transfer.chunk`**: `{ "transfer_id", "chunk_index", "offset", "data_b64", "chunk_sha256", "circle_mac", "sender_peer_id"?, "expires_at_ms"? }` -> mandatory `circle_mac` + offset/len/SHA-256 checks, writes at `offset`; unique final-chunk winner verifies whole-file SHA-256 and atomically publishes `file_name`, returning `completed: true` & `state: "completed"`.
4. **`transfer.status`**: `{ "transfer_id": "<id>" }` returns single-session progress (`qos_class`, `max_inflight_chunks`, `received_chunks`, `total_chunks`, `received_bytes`, `progress_bps`, `missing_ranges`, `state`, `expires_at_ms`, `chunk_bitmap`); `{}` preserves the Wave 15A summary plus `pipe_active_count` / `pipe_history_count`.
5. **`transfer.list`**: optional `{ "state": "all"|"offered"|"active"|"completed"|"canceled"|"failed"|"expired", "circle_id", "limit" (1..=128, default 32) }` -> bounded `.take(limit + 1)` under mutex returning `count`, `has_more`, `active_count`, `history_count`, `transfers[]`.
6. **`transfer.cancel`**: `{ "transfer_id", "reason"? }` -> idempotently cancels transfer and unlinks `.flx-part.*` without awaiting external I/O, returning `state`, `already_terminal`, `part_removed`.

### Rust SDK & CLI

- **Rust SDK (`flx_daemon::link_core`)**: `transfer_offer`, `transfer_accept`, `transfer_chunk`, `transfer_status`, `transfer_list`, `transfer_cancel` (plus methods on `LinkCoreClient`).
- **CLI**:
  ```bash
  flxctl --json transfer offer --peer peer-mac --source-path ./archive.bin [--circle personal] [--chunk-size 262144] [--qos object_stream] [--ttl 3600]
  flxctl --json transfer accept --id <transfer_id> --dest-dir ./downloads [--overwrite]
  flxctl --json transfer chunk --id <transfer_id> --index 0 --offset 0 --data-file ./c0.bin --raw --circle-mac <64-hex>
  flxctl --json transfer status --id <transfer_id>
  flxctl --json transfer list --state active --limit 32
  flxctl --json transfer cancel --id <transfer_id> --reason "user_abort"
  ```

---

## 6.6 Four-Lane Low-Latency Real-Time Stream Pipe (`stream.*` / `sovereign.stream.v1`)

Pure L1 four-lane QoS byte-frame stream pipe reusing `flx_mesh::QosLane` / `FourLanePolicy` weights for real-time signaling, control tunnels, high-frequency spatial sensors, and low-latency audio/video transport (**zero codec/media/render logic and zero payload inspection**).

### Hard Limits & Security Invariants

| Limit / Guardrail | Value / Rule |
|---|---|
| Fixed 4 Lanes & Weights | `signaling` (w=16, reliable), `control_tunnel` (w=12, reliable), `spatial_sensor` (w=6, drop-oldest), `realtime_av` (w=8, drop-oldest) |
| `MAX_ACTIVE_STREAMS` / `MAX_HISTORY_STREAMS` | `32` concurrent open streams (`CONFLICT` at capacity), `64` closed/revoked/expired history ring |
| `MAX_FRAMES_PER_LANE` | `128` buffered frames per lane (`realtime_av`/`spatial_sensor` drop oldest & increment `dropped_overflow`/`dropped_stale`; `signaling`/`control_tunnel` return explicit `CONFLICT` backpressure) |
| `MAX_STREAM_PAYLOAD_BYTES` | `256 KiB` decoded (`1..=262_144` bytes) strict RFC 4648 base64; redacted in `Debug` and excluded from audit logs |
| `ttl_secs` / `max_age_ms` Clamping | Stream `ttl_secs`: `1..=86_400` (default `3600`); frame `max_age_ms`: `1..=60_000` (default `500 ms` real-time, `5000 ms` control); both `expires_at_ms` and frame deadlines are clamped to hard ceilings (anti-pinning) |
| Scheduling (`stream.recv`) | Purges expired frames (`dropped_expired`), then dequeues via strict priority (`signaling` > `control_tunnel`) + SWRR/WFQ anti-starvation floor across `realtime_av`/`spatial_sensor` (or single `lane` filter); bounded `limit` `1..=64` (default `16`) |
| Circle Auth, MAC & Revocation | `0600` UDS auth, `deny_unknown`, strict trim, `untrusted_external` rejected (`UNAUTHORIZED`), real `local_peer_id` outbound signing, mandatory domain-separated `circle_mac` binding `(circle_id, stream_id, sender_peer_id, lane, seq, expires_at_ms, payload_b64)` with constant-time verification and strict `sender_peer_id` binding; `mesh.forget` and `brain.device.revoke` (primary + cascaded wearables) immediately close streams and clear all 4 lane buffers; `network.roam` purges expired frames and records `roam_epoch` |

### RPC Contract (`facts` inside `ResponseEnvelope`)

1. **`stream.open`**: `{ "peer_id", "circle_id"?, "stream_id"?, "owner_app"?, "transport_mode"? ("datagram_hybrid" default | "reliable_only"), "fec_enabled"? (default `true` for `datagram_hybrid`, `false` for `reliable_only`), "ttl_secs"?, "expires_at_ms"?, "require_online"? }` -> returns `stream_id`, `circle_id`, `peer_id`, `local_peer_id`, `owner_app`, `state: "open"`, `transport_mode`, `fec_enabled`, `lane_delivery` (`realtime_av`/`spatial_sensor`: `unreliable_datagram` under `datagram_hybrid`; `signaling`/`control_tunnel`: `reliable_ordered`), `active_path` (`lan_direct` | `p2p_punch` | `relay_fallback`), `path_switches`, `abr`, `fec_blocks_encoded`, `fec_blocks_recovered`, `fec_shards_recovered`, `fec_inflight_blocks`, `expires_at_ms`, `lanes`, `lane_depths`.
2. **`stream.send`**: `{ "stream_id", "lane", "seq", "payload_b64", "circle_mac"?, "sender_peer_id"?, "max_age_ms"?, "expires_at_ms"?, "direction"? ("outbound"|"inbound") }` -> `outbound` signs with real `local_peer_id` and returns `circle_mac`; `inbound` enforces mandatory `circle_mac` and binds `sender_peer_id == stream.peer_id`.
3. **`stream.recv`**: `{ "stream_id", "lane"?, "limit"? (1..=64, default 16) }` -> returns `count`, `frames[]`, `lane_depths`, `dropped_expired`, `dropped_overflow`, `dropped_stale`, `anti_starvation_grants`, `has_more`.
4. **`stream.feedback`**: `{ "stream_id", "rtt_ms" (0..=60000), "loss_rate_bps" (0..=10000), "jitter_ms"?, "acked_bytes"?, "window_ms"? (1..=60000), "probed_path"? ("lan_direct"|"p2p_punch"|"relay_fallback"), "lan_available"?, "p2p_available"? }` -> updates the pure-integer EWMA ABR estimator (`estimated_bandwidth_kbps`, AIMD `recommended_bitrate_kbps`, `congestion_state`: `healthy`|`degraded`|`congested`, `fec_redundancy_bps`) and smoothly switches `active_path` (`lan_direct` preferred when RTT `< 15ms`, falling back to `p2p_punch` or `relay_fallback`) without dropping `stream_id` or queued reliable control frames.
5. **`stream.fec_encode`** / **`stream.fec_recover`** (Wave 73): wired directly to `flx_mesh::fec::RealtimeFecCodec` (`1 <= k <= 16`, `0 <= m <= 8`, shard `<= 65_536 B`, bounded `MAX_FEC_BLOCKS = 16` oldest-evicting reassembly buffer per stream, mandatory `CircleManager` shard MACs + `sender_peer_id` binding + `expires_at_ms` clamp). `stream.fec_encode` auto-selects `(k, m)` from the stream's ABR `fec_redundancy_bps` (or explicit `parity_shards`/`redundancy_bps`); `stream.fec_recover` reconstructs all `k` original opaque frames byte-for-byte once `>= k` authenticated shards arrive and increments `fec_blocks_recovered` / `fec_shards_recovered` exposed on `stream.status`.
6. **`stream.probe`** (Wave 73): `{ "stream_id", "target", "count"? (1..=16, default 4), "timeout_ms"? (20..=2000, default 250), "acked_bytes"?, "window_ms"?, "probed_path"?, "lan_available"?, "p2p_available"? }` -> validates `target` via full SSRF / non-canonical IPv4 / NAT64 / `.local` / cross-circle `.flx` guards, executes real async UDP ping/pong probes via `flx_mesh::path_probe::UdpPathProber` (zero locks held during I/O), and feeds measured `rtt_ms`/`jitter_ms`/`loss_rate_bps` into the stream's ABR & path switcher.
7. **`stream.close`**: `{ "stream_id", "reason"? }` -> idempotently closes the stream and clears all 4 lane buffers and inflight FEC blocks, returning `state`, `already_closed`, `cleared_frames`, `reason`.
8. **`stream.status`**: `{ "stream_id"?, "circle_id"?, "limit"? (1..=64, default 32) }` -> single-stream telemetry (including `transport_mode`, `fec_enabled`, `lane_delivery`, `active_path`, `path_switches`, `last_path_switch_ms`, `abr`, `fec_blocks_encoded`, `fec_blocks_recovered`, `fec_shards_recovered`, `fec_inflight_blocks`) or bounded global 4-lane depths, sent/received/dequeued/dropped counters, and `active_streams` (`.take(limit + 1)` under lock).

### Rust SDK & CLI

- **Rust SDK (`flx_daemon::link_core`)**: `stream_open`, `stream_send`, `stream_recv`, `stream_feedback`, `stream_fec_encode`, `stream_fec_recover`, `stream_probe`, `stream_close`, `stream_status` (plus methods on `LinkCoreClient`).
- **CLI** (reuses `O_NOFOLLOW | O_NONBLOCK` bounded file/stdin readers):
  ```bash
  flxctl --json stream open --peer peer-mac [--circle personal] [--owner-app mgo] [--transport-mode datagram_hybrid] [--fec-enabled true] [--ttl 3600]
  flxctl --json stream send --id <stream_id> --lane signaling --seq 1 --payload-file ./frame.bin --raw
  cat ./av.bin | flxctl --json stream send --id <stream_id> --lane realtime_av --seq 2 --stdin --raw --max-age-ms 500
  flxctl --json stream recv --id <stream_id> [--lane realtime_av] [--limit 16]
  flxctl --json stream feedback --id <stream_id> --rtt-ms 8 --jitter-ms 1 --loss-rate-bps 0 --acked-bytes 5000000 --window-ms 1000 --probed-path lan_direct
  flxctl --json stream fec-encode --id <stream_id> --frame-b64 <b64> --frame-b64 <b64> [--parity-shards 2]
  flxctl --json stream fec-recover --id <stream_id> --block-id 1 --data-shards 10 --parity-shards 2 --shard 0:<b64>:<mac>
  flxctl --json stream probe --id <stream_id> --target <host:port> [--count 4] [--timeout-ms 250]
  flxctl --json stream status [--id <stream_id>]
  flxctl --json stream close --id <stream_id> --reason "session_end"
  ```

---

## 6.7 Anti-Poisoning Split-DNS Cache & MagicDNS Diagnostic Control Plane (`dns.*`)

Reuses `flx_core::dns::{UnifiedDnsEngine, DnsHealthWatchdog}` (bounded `MAX_DNS_CACHE_ENTRIES = 2048` LRU cache) and `CircleManager` hard circle isolation for `*.flx` MagicDNS (`0600` UDS auth, `deny_unknown`, `untrusted_external` rejected with `UNAUTHORIZED`):

1. **`dns.cache_stats`** (`{}`): read-only telemetry returning `entries`, `max_entries`, `hits`, `misses`, `flushes`, `poison_blocked`, `expired_evicted`, `magic_dns_circles`, `magic_dns_suffixes`, `fake_ip_entries`, `fake_ip_capacity`.
2. **`dns.flush_cache`** (`{ "domain"?, "circle_id"? }`): audited cache flush for all entries, a single normalized domain, or a circle's `.flx` suffix (rejects cross-circle `.flx` flush with `UNAUTHORIZED`), returning `scope`, `flushed_count`, `remaining_entries`.
3. **`dns.explain_split`** (`{ "domain", "circle_id"?, "answer_ips"? }`): explains split-DNS routing (`magic_dns` / `cn_direct_dns` / `overseas_encrypted_dns` / `local_bypass`) with strict `circle_id` hard isolation on `*.flx` (defaulting to `personal`). When `answer_ips` (max 32 IPs) is provided for an `overseas_encrypted_dns` domain, blocks private/loopback/Bogon/CGNAT/Fake-IP/NAT64/non-global IPv6 answers (`poisoned: true`, increments `poison_blocked`) and returns `blocked_ips` + safe `sanitized_ips`.
- **Rust SDK (`flx_daemon::link_core`)**: `dns_cache_stats`, `dns_flush_cache`, `dns_explain_split` (plus methods on `LinkCoreClient`).
- **CLI**:
  ```bash
  flxctl --json dns stats
  flxctl --json dns flush [--domain www.baidu.com] [--circle personal]
  flxctl --json dns explain api.openai.com [--circle personal] [--answer-ip 127.0.0.1 --answer-ip 104.18.7.192]
  ```

---

## 6.8 Silent Subscription Auto-Refresh Scheduler & EWMA Auto-Failover (`sub.schedule_*` / `health.*failover*`)

Pure L1 bounded subscription scheduler (`SubScheduler`, `MAX_SCHEDULED_SUBS = 64`) and EWMA dead-node auto-failover engine (`EwmaAutoFailoverEngine`, `MAX_FAILOVER_GROUPS = 64`). All RPCs enforce `0600` UDS auth, `deny_unknown`, strict trim, `untrusted_external` rejection (`UNAUTHORIZED`), zero raw subscription URL/token leakage, full `http_fetch`/`sub_fetch` SSRF defense, and `StrictHold` exit-pool boundaries.

### Subscription Silent Auto-Refresh (`sub.schedule_*`)

1. **`sub.schedule_set`** (Human-only): `{ "sub_id", "enabled"?, "interval_secs"? }` (`interval_secs` in `900..=604_800`, default `43_200` / 12h; rejects missing subscription with `NOT_FOUND`).
2. **`sub.schedule_status`** (Read-only): `{ "sub_id"? }` -> returns global or per-subscription `enabled`, `interval_secs`, `next_run_at_ms`, `last_attempt_at_ms`, `last_success_at_ms`, `last_error_code` (fixed machine code only, zero URL/token), `consecutive_failures`, `backoff_secs` (`min(300 * 2^(fail-1), 21_600)`, capped at 6h), `total_refreshes`, `total_preserved_on_error`.
3. **`sub.schedule_tick`** (Human-only): `{ "sub_id"?, "now_ms"?, "force"? }` -> executes due/forced silent refreshes without holding locks across network I/O. On empty/malformed/HTTP-error/timeout/SSRF responses, **100% preserves existing valid nodes and active outbound** while incrementing `consecutive_failures` and exponential backoff; on success, atomically swaps nodes, resets backoff, and advances `next_run_at_ms`.

### EWMA Dead-Node Auto-Failover (`health.failover_status` / `health.evaluate_failover`)

1. **`health.failover_status`** (Read-only): `{ "group"? }` -> returns `config` (`failure_threshold` `1..=10` default `3`, `cooldown_ms` `1_000..=300_000` default `30_000`), `total_switches`, `suppressed_flaps`, `pool_exhausted_count`, and per-group `last_switch` records.
2. **`health.evaluate_failover`**: `{ "group"?, "consecutive_failures"?, "now_ms"?, "strict_hold"?, "failure_threshold"?, "cooldown_ms"? }` -> when the active outbound hits `failure_threshold` (or is unhealthy/quarantined), selects the lowest-EWMA **dialable** healthy node strictly within the same group/pool (skipping non-dialable protocols & placeholders), suppresses rapid flapping within `cooldown_ms` (`suppressed_by_cooldown: true`), and under `StrictHold` fails safe with `pool_exhausted: true` without escaping the locked pool. Returns `switched`, `previous_outbound`, `selected_outbound`, `suppressed_by_cooldown`, `strict_hold_preserved`, `pool_exhausted`, `reason`, `last_switch`.

### Rust SDK & CLI

- **Rust SDK (`flx_daemon::link_core`)**: `sub_schedule_set`, `sub_schedule_status`, `sub_schedule_tick`, `health_failover_status`, `health_evaluate_failover` (plus methods on `LinkCoreClient`).
- **CLI**:
  ```bash
  flxctl --json sub-schedule set <sub_id> [--enabled true|false] [--interval-secs 43200]
  flxctl --json sub-schedule status [<sub_id>]
  flxctl --json sub-schedule tick [<sub_id>] [--now-ms <ms>] [--force]
  flxctl --json failover status [<group>]
  flxctl --json failover evaluate [<group>] [--consecutive-failures 3] [--now-ms <ms>] [--strict-hold]
  ```

---

## 6.9 Per-Circle Hard-Isolated Exit Node Auto-Failover (`circle.exit_failover`)

Backed by `flx_mesh::CircleExitFailover` and live `CircleManager` membership truth. Enforces `0600` UDS capability token authentication, strict `deny_unknown_fields`, fail-closed `untrusted_external` rejection (`UNAUTHORIZED`), Human-only mutation for `register` / `revoke`, permanent disqualification of revoked peers, and hard per-`circle_id` isolation (`circle_isolated: true`; exit nodes in another circle such as `work` are structurally unreachable from `personal`).

- **Request `params`** (`deny_unknown` enforced):
  - `action`: optional `"resolve"` (default) | `"register"` | `"revoke"` | `"set_health"` | `"status"`
  - `circle_id`: target circle slug (required except optional on `status`)
  - `requester_peer_id`: online requester peer inside `circle_id` (required for `resolve`; optional on `revoke`/`set_health` to immediately re-resolve)
  - `peer_id`: exit candidate peer inside `circle_id` (required for `register`, `revoke`, `set_health`)
  - `mode` / `target_group_id` / `priority` (optional on `register`; inherits circle's `vpn_share_policy` when omitted)
  - `healthy` / `rtt_ms` (for `set_health`)
- **Response `facts`** (`code == "OK"`):
  - `selected_exit_peer_id` (`string | null`), `verdict` (`"selected"` | `"no_available_exit"`), `failover_occurred` (`bool`), `previous_exit_peer_id` (`string | null`), `failover_reason` (`null` | `"peer_offline_or_removed"` | `"exit_revoked"` | `"exit_unhealthy"` | `"policy_incompatible"` | `ExitDenyReason`), `circle_isolated: true`, `recent_events`.
- **Error codes**: `INVALID_ARGUMENT` (unknown JSON field, invalid `action`/`circle_id`/`peer_id`/`mode`), `UNAUTHORIZED` (`untrusted_external`, non-Human `register`/`revoke`), `NOT_FOUND` (missing circle or peer).
- **CLI**: `flxctl --json circle exit-failover --circle <id> [--requester <id>]` (defaults to `resolve` when `--requester` is given, or `status` otherwise).

---

## 6.10 P2P Relay-to-Direct Auto-Upgrade (`mesh.path_*`) & Five-Dimensional Routing Enhancements (`rules.*`)

### Mesh Path Status & Real UDP Auto-Upgrade Probe (`mesh.path_status` / `mesh.path_probe`)

Backed by `flx_mesh::RelayDirectUpgradeSession`, `UdpPathProber`, `PathSwitchEngine`, and `CircleExitFailover` (`0600` UDS auth, strict `deny_unknown`, fail-closed `untrusted_external` rejection, per-circle hard isolation, and immediate revocation blocking after `mesh.forget` / `brain.device.revoke`):

1. **`mesh.path_status`** (`{ "peer_id"?, "circle_id"? }`): returns current per-peer transport path state (`active_path`: `"direct"` | `"relay"` | `"probing"`, `path_tier`, `rtt_ms`, `p50_rtt_ms`, `p99_rtt_ms`, `upgrade_count`, `fallback_count`, `control_frames_delivered`, `zero_control_loss`, `last_switch_ms`) together with the circle's `exit_failover` summary (`selected_exit_peer_id`, `vpn_share_mode`, `recent_failover_count`, `latest_failover_event`, `circle_isolated: true`).
2. **`mesh.path_probe`** (`{ "peer_id", "circle_id"?, "direct_addr"?, "relay_addr"?, "probe_rounds"? (1..=16, default 4) }`): validates `direct_addr` / `relay_addr` against full SSRF guards (production strictly blocks loopback, RFC1918 private, CGNAT, link-local, Fake-IP, NAT64, non-global IPv6, and `.local`; loopback `127.0.0.1` is permitted ONLY under explicit test-mode `allow_loopback_sub_fetch()`), executes real async UDP hole-punching & Relay→Direct upgrade evaluation with zero locks held across I/O, and returns updated `active_path`, measured `p50_rtt_ms`/`p99_rtt_ms` (`>= 1 ms` when reachable, `null` when unreachable), `upgraded: bool`, `zero_control_loss: true`, and `exit_failover`.
- **CLI**:
  ```bash
  flxctl --json mesh path-status [--peer <id>] [--circle <id>]
  flxctl --json mesh path-probe --peer <id> [--circle <id>] [--direct-addr <host:port>] [--relay-addr <host:port>] [--probe-rounds 4]
  ```

### Five-Dimensional Zero-Regex Routing Enhancements (`rules.test` / `rules.set` / `rules.list`)

1. **`rules.test`**: accepts full URLs (e.g. `https://api.github.com/repos/a/b?k=v`, `http://example.org:8080/path`, `github.com`), rejects control/invisible characters, strips credentials and query/fragment parameters before logging or echoing `input_target`, enforces `deny_unknown` + `untrusted_external` rejection, and returns `normalized_host`, `matched_rule`, `target_outbound`, and `dns_split_route` (`magic_dns` | `cn_direct_dns` | `overseas_encrypted_dns` | `local_bypass`, reusing Wave 73 `dns.explain_split`) alongside all legacy fields.
2. **`rules.set` / `rules.list` (`app_process` process-tree inheritance)**: enforces `deny_unknown` on top-level and condition payloads while supporting both legacy `include_children` and Wave 81A `include_child_processes: bool` (default `true`) plus optional `executable_name`, emitting all three on `app_process` views for 100% backward compatibility with existing macOS clients.

---

## 6.11 Live L1 Multi-Tunnel & Failover Observability (`l1.observability`)

Read-only, zero-secret-leakage telemetry endpoint over the shared `0600` `flx.sock` control plane (enforces strict `deny_unknown` and fail-closed `untrusted_external` rejection) giving `mgo`, `sen`, `emo`, `ori`, humans (`flxctl`), and AI agents (`flxctl mcp`) equal observability:

- **RPC**: `l1.observability` (`{}` or standard metadata keys only) -> returns:
  - `tunnels`: `active_count`, `idle_reaped`, `total_active_conns`, `total_bytes_tx`, `total_bytes_rx`, `by_qos_class` (aggregated per `QosClass`), `by_reuse_key` (aggregated per `reuse_key` slug).
  - `connections`: `active_count`, `total_opened`, `total_closed`, `total_upload_bytes`, `total_download_bytes`.
  - `pipes`: `sync_topics`, `sync_outbox`, `sync_inbox`, `stream_active`, `transfer_active`.
  - `dns`: `cache_entries`, `cache_capacity`, `cache_hits`, `cache_misses`, `cache_flushes`, `poison_blocked`, `fake_ip_entries`, `china_direct_queries`, `overseas_queries`.
  - `failover`: `active_node`, `failover_count`, `suppressed_flaps`, `pool_exhausted_count`, `strict_hold`.
  - `sysproxy`: `managed_active`, `snapshot_present`, `startup_recovered`.
- **Rust SDK (`flx_daemon::link_core`)**: `client.l1_observability().await` / `l1_observability(&client).await`.
- **CLI & MCP (Human-AI Parity)**:
  ```bash
  flxctl --json l1 observability
  # MCP tool: flx_l1_observability
  ```

---

## 6.12 Real-Time Capture Waterfall, Rewrite/Mock, SSRF-Guarded Replay & Redacted HAR 1.2 (`capture.*`)

Unified HTTP/HTTPS observability & rewrite control plane over the `0600` `flx.sock` UDS (strict `deny_unknown`, fail-closed `untrusted_external` rejection, mandatory sensitive-domain fail-closed bypass, and zero-mock real stage timings):

- **Fail-Closed Sensitive Privacy Bypass (Non-Negotiable)**:
  - Banking/payment/finance domains, Apple/iCloud system domains, OAuth/SSO identity providers, password vaults, loopback/private/RFC1918/link-local/Fake-IP/non-global IPs, `.local`/`.internal` hosts, and malformed hosts are **ALWAYS** bypassed (`decrypted: false`, `rewritten: false`, `mocked: false`, `bypassed_reason != null`).
  - Built-in sensitive bypass cannot be disabled; optional `custom_bypass_domains` only extends bypass coverage.
- **Honest Stage Timings**: `dns_ms`, `connect_ms`, `tls_ms`, `ttfb_ms`, `total_ms` report real measured `>= 1 ms` durations or `null` when a stage did not execute (never fake `0 ms`).
- **RPC Methods**:
  1. **`capture.waterfall`** (`{ "limit"?, "offset"?, "host"?, "method"?, "status"?, "only_rewritten"?, "only_bypassed"? }`): paginated newest-first waterfall query + current `capture_enabled`, `https_decrypt_enabled`, `privacy_bypass_enabled`, `rewrite_rule_count`, and `proxy_listen_addr`. All URLs and headers are redacted.
  2. **`capture.rewrite_set`** (Human-only audited mutation; `{ "rules"?, "capture_enabled"?, "https_decrypt_enabled"?, "custom_bypass_domains"?, "reason"? }`): installs validated `RewriteRule`s (host/path/method matching, request/response header add/replace/remove, URL rewrite, and local `mock_response` `status`/`headers`/`body`), rejecting CRLF injection and AI/untrusted actors.
  3. **`capture.rewrite_list`** (`{}`): read-only view of active rewrite/mock rules and privacy bypass posture.
  4. **`capture.replay`** (`{ "entry_id", "timeout_ms"? (500..=30000), "reason"? }`): replays a captured non-sensitive request reusing production SSRF guards (`127.0.0.1`/private/link-local/CGNAT/Fake-IP/NAT64 rejected in production; loopback allowed only under test-only `DaemonRuntime::with_loopback_sub_fetch_allowed()`), returning real `status`, `dns_ms`/`connect_ms`/`tls_ms`/`ttfb_ms`/`total_ms`, and `replay_entry_id`.
  5. **`capture.export_har`** (`{ "limit"?, "host"?, "entry_ids"? }`): exports standards-compliant HAR 1.2 (`log.version == "1.2"`, `log.creator.name == "flx"`) with mandatory defense-in-depth redaction replacing `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie`, `X-Api-Key`, `Token`, and sensitive query/fragment parameters with `[REDACTED]`.
- **CLI & MCP (Human-AI Parity)**:
  ```bash
  flxctl --json capture waterfall [--limit 50] [--host <h>] [--only-rewritten] [--only-bypassed]
  flxctl --json capture rewrite list
  flxctl --json capture rewrite set --rules-json '<json>' [--https-decrypt true|false]
  flxctl --json capture replay <entry_id> [--timeout-ms 5000]
  flxctl --json capture export-har [--limit 200] [--host <h>]
  # MCP tools (read-only/safe): flx_capture_waterfall, flx_capture_rewrite_list, flx_capture_replay, flx_capture_export_har
  ```

---

## 6.13 Five-Dimensional Zero-Regex Rule Drafts, M:N Multi-Exit, GeoIP/GeoSite Atomic Hot-Reload & `.flx` MagicDNS Isolation (`rules.draft` / `rules.geosite_*` / `dns.*`)

- **AI/Human Rule Draft Validation & Preview (`rules.draft`)**: strictly read-only (`preview_only: true`, `requires_human_apply: true`; never mutates `ControlPlane` or `rules.json`). Enforces `deny_unknown` and `untrusted_external` rejection (`UNAUTHORIZED`), strips URL credentials/queries/fragments, parses natural-language CN/EN prompts or structured `condition` DTOs in zero-regex O(n) time, flags Anti-Self-Lockout conflicts (`anti_self_lockout_conflict`), and reports live `outbound_available` plus ready-to-apply `apply_params` for Human `rules.set`.
- **M:N Concurrent Multi-Exit & Selective Disconnect**: per-rule independent outbounds (`exit-jp`, `exit-us`, `direct`, `block`) route concurrently over `MixedInbound`; hot-reloading a rule via `rules.set` (or grabbing a live host from `conn.list`) selectively disconnects ONLY affected connections (`closed_affected_conns`, `preserved_conns`) while preserving unaffected streams.
- **GeoIP/GeoSite Atomic Hot-Reload (`rules.geosite_status` / `rules.geosite_update`)**: enforces `deny_unknown`, `untrusted_external` rejection, production SSRF guards, SHA-256 verification, and 8 MiB OOM cap; malformed or tampered updates fail closed (`degraded_to_existing: true`) preserving the previous verified pack without interrupting traffic, while valid hot-reloads atomically update `RoutingEngine`, `MixedInbound`, selective disconnect, and Split-DNS (`matched_geosite_cn`).
- **`.flx` MagicDNS Physical Cross-Circle Isolation (`dns.resolve` / `dns.explain_split` / `dns.cache_stats`)**: `.flx` names (`<device>.<circle>.flx`) never allocate Fake-IPs or leak to public upstreams across `Rule`/`Global`/`Direct` modes; Circle A querying Circle B returns `cross_circle_magic_dns_denied` (`dns.explain_split`) and `NOT_FOUND` NXDOMAIN (`dns.resolve`) with zero existence oracle or IP leak.
- **CLI & MCP Symmetry (Human-AI Parity)**:
  ```bash
  flxctl --json rules list
  flxctl --json rules test <target> [--app <name>] [--ancestor <name>] [--port <p>] [--path <p>] [--circle <id>]
  flxctl --json rules draft <prompt> [--outbound <o>] [--note <n>]
  flxctl --json rules geo-status [--domain <d>] [--ip <ip>]
  flxctl --json rules geo-update <url> [--sha256 <hex>] [--force]
  flxctl --json dns resolve <domain> [--circle <id>]
  flxctl --json dns explain <domain> [--circle <id>] [--answer-ip <ip>]
  flxctl --json dns stats
  # MCP tools (read-only/safe): flx_rules_list, flx_rules_test, flx_rules_draft, flx_geo_status, flx_dns_explain_split, flx_dns_cache_stats
  ```

---

## 6.14 Single-Switch `utun` Anti-Loop Self-Heal (`< 300ms`) & Five-App Concurrent L1 Interop (`ori` / `mgo` / `sen` / `jvs`)

- **Full-Protocol `utun` Anti-Loop Policy (`flx_core::UtunAntiLoopPolicy`)**: under the single master switch, TCP / UDP / QUIC / UDS transparent capture deterministically exempts local outbound proxy sockets, UDS control-plane sockets (`flx.sock`), `fwmark` bypass sockets, low-TTL/hop-limit (`<= 1`) packets, loopback (IPv4/IPv6/IPv4-mapped), RFC1918/ULA private LAN, link-local, CGNAT/Mesh (`100.64.0.0/10`), multicast/broadcast, active upstream proxy node IPs, and DoH/DoT upstream resolver IPs extracted from `UnifiedDnsConfig`.
- **Sleep-Wake & Wi-Fi↔5G `< 300ms` Zero-Drop Self-Heal (`network.roam` / `network.recover`)**:
  - `network.roam` (with optional validated `egress_iface` and `close_stale_conns: false`) and `network.recover` atomically rebuild `utun` route plans and DNS leases (`utun_lease_generation`, `utun_dns_lease_epoch`, `recovery_us` / `within_300ms_sla`), flush stale DNS/session caches, refresh `AdaptiveNodeScorer`/`ProtocolLadder`, and propagate `roam_epoch` to active `stream.*` sessions without dropping reliable control frames or live L1 tunnels (`< 300ms` SLA).
  - Live `utun` lease telemetry (`active`, `lease_generation`, `dns_lease_epoch`, `egress_iface`, `last_heal_duration_us`, `total_heals`, `startup_recovered`, `snapshot_present`) is exposed read-only under `l1.observability.facts.utun`.
  - Graceful `daemon.stop` / shutdown atomically rolls back both `utun` and `sysproxy` (`utun_rolled_back`, `sysproxy_restored`, zero leftover `0600` snapshot files); unclean crashes auto-recover on next startup with audited `utun_crash_recovered` & `sysproxy_crash_recovered` entries.
- **Four-Client Five-App Concurrent L1 Interop over `0600` `flx.sock`**:
  - `ori`: `stream.*` on `Interactive` lane (canonical alias of `control_tunnel`) low-latency bidirectional frames with 0-drop survival across wake/NIC switch.
  - `mgo`: `stream.*` (`realtime_av` + GF(256) FEC 10% deterministic loss → 100% byte-exact recovery + real UDP probe) and SSH (`control_tunnel`) / RDP (`realtime_av`) `tunnel.*`.
  - `sen`: `tunnel.*` (`database_long_lived` multi-hop `socks5://` + `http://` with `reuse_key` deduplication) and `transfer.*` (16-way concurrent resumable chunks with `missing_ranges` bitmap & 100% SHA-256 verification).
  - `jvs`: dual-circle E2EE `sync.*` (0 cross-circle leakage, fail-closed MAC/revocation), `l1.observability`, and wake / Wi-Fi↔5G self-heal orchestration.

---

## 6.15 Self-Evolving Routing Engine (`route.evolve_*`)

- **Deterministic Pure-Integer Engine (`flx_core::AutoEvolveRoutingEngine`)**: zero floating-point/random jitter, bounded LRU capacity (`<= 256` targets, `<= 16` exits/target), locally distilling `(domain_or_app) -> (best_exit, ladder_tier, score, ttfb_ms, loss_bps, rst_count, sample_count, updated_at)` from real positive `ttfb_ms` (`1..=60000`, fake `0ms` rejected), `loss_bps` (`0..=10000`), TCP `rst_count`, and `dpi_intercepted` observations.
- **Three Iron Laws**:
  1. **0 ms Human Explicit Rule Absolute Priority**: any explicit human rule (process tree, domain, Geo, CIDR, ServicePack, Block, NodePolicy, Anti-Self-Lockout pin, or `Direct` mode) immediately supersedes auto-evolve preferences (`yielded_to_human_rule: true`, `evolve_applied: false`).
  2. **Seamless Failover + Cooldown Hysteresis + `StrictHold`**: consecutive RSTs (`>= 2`), high loss (`>= 2500 bps`), or DPI interception immediately cools the failing exit with exponential backoff, escalates `ProtocolTier` (`quic_high_throughput` → `stealth_tcp_utls` → `covert_tunnel` → `fallback`), and switches to the healthiest alternate proxy exit without ever silently degrading to plaintext `direct` (`escaped_to_direct: false`).
  3. **Full Observability + One-Click Reset + `0600` Persistence**: persisted atomically to `auto-evolve-routing.json` (`0600`, `.bak` recovery) with URL credentials, queries, paths, and fragments stripped (zero plaintext secrets).
- **UDS JSON-RPC 2.0 (`0600`, `deny_unknown_fields`, fail-closed `untrusted_external`)**:
  - `route.evolve_status`: returns `enabled`, `strict_hold`, `entry_count`, `total_observations`, `total_switches`, `total_failovers`, Top `preferences[]`, and optional live human-priority `resolved` decision for `target`.
  - `route.evolve_observe`: ingests real `ttfb_ms`/`loss_bps`/`rst_count`/`dpi_intercepted` samples, synchronizes `ProtocolLadder` & `AdaptiveNodeScorer`, and returns `observation` + `effective_route`.
  - `route.evolve_reset`: clears one normalized `target` or all distilled preferences with audited receipt (`cleared_count`, `remaining_count`).
- **CLI & MCP Symmetry (Human-AI Parity)**:
  ```bash
  flxctl --json route evolve-status [--limit 50] [--target <domain|app:name>]
  flxctl --json route evolve-reset [<target>] [--reason <text>]
  flxctl --json route evolve-observe <target> --exit <node> --ttfb-ms <n> [--loss-bps <n>] [--rst-count <n>] [--dpi]
  # MCP tools (read-only/safe): flx_route_evolve_status, flx_route_evolve_reset
  ```

---

## 6.16 Surge-Grade Live Flow Timeline, One-Click Diagnosis & Zero-YAML Quick Rule (`conn.timeline` / `conn.diagnose` / `conn.quick_rule`)

Real-time Surge-grade connection diagnostics over the `0600` `flx.sock` UDS (`deny_unknown_fields`, fail-closed `untrusted_external` rejection, strict zero-fake-`0ms` honest timings where unmeasured stages are omitted/`None`):

- **`conn.timeline`** (read-only):
  - Params: `{ group_by?: "app"|"process"|"domain"|"none", filter?: "all"|"slow"|"blocked"|"proxy"|"direct", limit?: 1..=512 }`.
  - Facts: `{ group_by, filter, total, counts: { all, slow, blocked, proxy, direct }, groups: [{ key, count, slow_count, blocked_count, connections: [{ id, host, process_name?, app_name?, outbound, status, dns_ms?, connect_ms?, tls_ms?, ttfb_ms?, rtt_ms?, up_bytes, down_bytes }] }] }`.
- **`conn.diagnose`** (read-only):
  - Params: `{ id?: string, host?: string, process_name?: string }` (at least one required; URL credentials/query/fragment stripped).
  - Combines live connection timings, active routing rules, Split-DNS route, node latency/health, and `AutoEvolveRoutingEngine` / `ProtocolLadder` state to emit `{ verdict: "ok"|"slow_exit"|"blocked"|"dns_split_mismatch"|"timeout_or_rst", reason, host, process_name?, matched_rule?, current_outbound, dns_ms?, connect_ms?, tls_ms?, ttfb_ms?, latency_ms?, suggested_rule?: { match_kind: "domain"|"process"|"app", pattern, action: "direct"|"proxy"|"block"|"exit", outbound?, include_child_processes? } }`.
- **`conn.quick_rule`** (strictly Human-only audited mutation, zero hand-written YAML):
  - Params: `{ match_kind: "domain"|"process"|"app", pattern, action: "direct"|"proxy"|"block"|"exit", outbound?, include_child_processes? }`.
  - Upserts the validated rule into `ControlPlane` (preserving Anti-Self-Lockout pins) and triggers selective `diff_affected_connections` invalidation (`{ applied: true, rule_id, disconnected_count, preserved_conns, closed_conn_ids }`) without disrupting unrelated connections.
- **CLI & MCP Symmetry (Human-AI Parity)**:
  ```bash
  flxctl --json conn timeline [--group-by app|process|domain|none] [--filter all|slow|blocked|proxy|direct] [--limit 100]
  flxctl --json conn diagnose [<host>] [--id <conn-id>] [--host <host>] [--process-name <name>]
  flxctl --json conn quick-rule --match-kind domain|process|app --pattern <p> --action direct|proxy|block|exit [--outbound <node>] [--include-child-processes]
  # MCP tools (read-only/safe): flx_conn_timeline, flx_conn_diagnose
  ```

---

## 7. Security & Taint Guardrails (Non-Negotiable)

- **Actor Separation**: `actor_kind: "ai"` + `actor_id: "<id>"` is subject to Anti-Self-Lockout pins, 2PC dead-man's switch, ephemeral TTL overlays, and human preemption. Outbound feedback relay (`anonymous-relay`), local bundle export (`local-bundle`), and circle creation/mutation strictly require `Actor::Human`.
- **Taint Isolation**: Any request tagged `trust: "untrusted_external"` (optionally with `client_plane: "emo" | "mgo" | "ori" | "sen"`) is rejected fail-closed (`UNAUTHORIZED`) on mutating or sensitive read RPCs.
- **Explicit Consent Gate**: `feedback.submit` requires `user_consented: true` AND `redaction_verified: true`; default-deny on any unredacted secret, host, IP, URI, or local user path.
