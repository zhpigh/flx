# flx Architecture Overview (Wave 7: Relay+P2P Fusion, Zero-Storage Relay Hub, Anti-Replay & Lean Gates)

`flx` is an Apache-2.0, clean-room Rust single-core VPN, universal P2P mesh, self-healing transport engine, and programmable network control plane designed for both **humans** and **AI agents**.

## 1. Layered Workspace Architecture (Strict 9-Crate One-Way DAG)

```
┌──────────────────────────────────┐ ┌──────────────────────────────────┐
│  flx-cli (`flxctl` + 14-tool MCP)│ │  flx-ffi (C11/C++ ABI staticlib  │
│                                  │ │   & cdylib -> `flx_core.h`)      │
└────────────────┬─────────────────┘ └─────────────────┬────────────────┘
                 └──────────────────┬──────────────────┘
                                    ▼
┌────────────────────────────────────────────────────────────────────┐
│  flx-daemon (0600 UDS JSON-RPC 2.0 + Capability Token + Runtime)  │
└──────────────────┬─────────────────────────────────┬───────────────┘
                   ▼                                 │
┌───────────────────────────────────────────────┐    │
│  flx-heal (Protocol Escalation Ladder,        │    │
│   Captive Portal Auth, Happy Eyeballs v2,     │    │
│   PMTU Clamp, Proxy-over-Proxy, DNS Heal)     │    │
└──────────┬────────────────────────┬───────────┘    │
           ▼                        ▼                ▼
┌──────────────────────┐ ┌───────────────────────────┐
│  flx-capture (Mixed, │ │  flx-mesh (Ed25519 ID,    │
│   Invalidation, TUN, │ │   CGNAT, STUN/ICE/443     │
│   SysProxy, KillSw,  │ │   Relay, QoS Anti-HoL,    │
│   Scene Auto-Switch) │ │   PortACL, PeerDrop)      │
└──────────┬───────────┘ └──────────────┬────────────┘
           └─────────────┬──────────────┘
                         ▼
┌────────────────────────────────────────────────────────────────────┐
│  flx-proto (P0 + P1/P2 Enterprise, Orthogonal Mesh Wire,          │
│             Encrypted DNS, Compact .flxgeo, EWMA Failover)        │
└────────────────────────────────┬───────────────────────────────────┘
                                 ▼
┌────────────────────────────────────────────────────────────────────┐
│  flx-core (Lossless Importers: URI/Clash/Sing-box/Surge/wg-quick/ │
│            Legacy Warn, 6 Themes, Trie Routing, Script Sandbox,   │
│            Five-Plane Taint Guard, 4 AI Guardrails, Future Traits)│
└────────────────────────────────┬───────────────────────────────────┘
                                 ▼
┌────────────────────────────────────────────────────────────────────┐
│  flx-i18n (200-Locale BCP-47 Registry + Embedded en/zh-Hans +     │
│            26-Pack Hot-Loader + Dual-Layer ResponseEnvelope)       │
└────────────────────────────────────────────────────────────────────┘
```

Every dependency edge is statically enforced in CI by `scripts/check-architecture.sh`:
- `flx-i18n`: `[]`
- `flx-core`: `["flx-i18n"]`
- `flx-proto`: `["flx-core", "flx-i18n"]`
- `flx-mesh`: `["flx-core", "flx-proto", "flx-i18n"]`
- `flx-capture`: `["flx-core", "flx-proto", "flx-i18n"]`
- `flx-heal`: `["flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-i18n"]`
- `flx-daemon`: `["flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-heal", "flx-i18n"]`
- `flx-cli`: `["flx-daemon", "flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-heal", "flx-i18n"]`
- `flx-ffi`: `["flx-daemon", "flx-core", "flx-proto", "flx-mesh", "flx-capture", "flx-heal", "flx-i18n"]` (no reverse dependencies allowed)

## 2. Backward-Compatible Multi-Ecosystem Config Importers & Future Traits (`flx-core`)

- **Lossless Importers (`config/`)**: Supports Share URIs, Base64 subscriptions, Clash YAML, Sing-box JSON, **Shadowrocket & Surge `.conf`** (`[General]`, `[Proxy]`, `[Proxy Group]`, `[Rule]`), **WireGuard `wg-quick .conf`** (`[Interface]` + multiple `[Peer]`), and legacy VPN descriptors (`L2TP/IPsec`, `PPTP`, `SoftEther`) with explicit `LegacyWeakCryptoWarning` diagnostics recommending `WireGuard`/`VLESS`/`Hysteria2`.
- **100-Year Connectivity Abstractions (`future.rs`, ADR 0005)**: `KeyExchangeSuite` (`X25519` + post-quantum `HybridX25519MlKem768`), `IntentRoute` (goal-driven AI connectivity mapped safely onto Anti-Self-Lockout + TTL + human-preemptible isolated proxies/leases), and `TransportMedium` (`IpInternet`, `QuicDatagram`, `HttpsRelay`, `LocalNearFieldMesh`, `DelayTolerantDtn`).

## 3. `flx-mesh`: Zero-Config Universal P2P Mesh Engine

- **Sovereign Cryptographic Identity & Zero-Account CGNAT**: Ed25519 `PeerIdentity` (`flx://peer/<pubkey_hex>`), BLAKE3 deterministic `100.64.0.0/10` virtual LAN assignment, plus interoperability with Tailscale, Headscale, ZeroTier, EasyTier, NetBird, and Nebula.
- **Real UDP LAN Nearby Discovery & Deterministic 6-Digit SAS (`flx-mesh/src/nearby*.rs`, `flx-daemon/src/handlers_nearby.rs`)**: Standard-socket UDP multicast (`239.255.70.76:41642`) with LAN broadcast fallback carrying compact ChaCha20-Poly1305 authenticated beacons (`FLXN1`: device name, OS kind, short pubkey fingerprint, listen port; automatic self-filtering and zero sensitive leakage), exposed via `mesh.nearby_discover` (returning real discovered peers + `trusted: bool`) and `mesh.sas_code` (deterministic symmetric `NNN NNN` BLAKE3 SAS derived from lexicographically sorted Curve25519/Ed25519 public keys) over UDS JSON-RPC and `flx-ffi`.
- **NAT Traversal, 443 Encrypted Relay & Debounced Roaming**: RFC 5389 STUN Binding codec/probe, UPnP/NAT-PMP/PCP descriptors, RFC 8445 IPv6-first ICE ranking, Disco probes, ChaCha20-Poly1305 encrypted 443 relay with seamless direct↔relay downgrade/upgrade, `UdpQosMonitor` anti-throttling switch, and `LinkSwitchDebouncer` preventing false SSE/WS drops during transient Wi-Fi RSSI flickers.
- **Remote Interconnect Primitives & Anti-HoL QoS**: `SubnetRouterTable`, `ExitNodeConfig`, `ServeFunnelRule`, default-deny `PortExposureAcl` (blocking high-risk `:17320` by default) with Ed25519-verified `(peer_node_id, peer_pubkey_fingerprint)` passthrough (`:17322`), `PeerDrop` encrypted chunked file transfer with SHA-256 & backpressure, `QosPacketScheduler` (preemptive `ControlTunnel` + bounded drop-oldest `RealtimeAv`), and loopback-only `MobileCompanionConfig`.

## 4. `flx-heal`: One-Click Self-Healing Connectivity Engine

- **Protocol Escalation Ladder**: `Direct (IPv6/IPv4)` → `UDP/QUIC` → `TCP+TLS` (including ClientHello fragmentation) → `443 WSS / H3 / Proxy-over-Proxy / Decentralized Relay`, requiring real bidirectional data proof before reporting `HealthyVerified`.
- **Root-Cause Self-Healing**: Captive Portal HTTP 302 detection entering isolated `CaptivePortalAuth` while keeping `KillSwitch` armed, Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 racing, automatic PMTU blackhole clamping (`1420 -> 1280`), corporate HTTP CONNECT proxy chaining, and DNS poison detection with clean resolver failover.

## 5. Control Plane (`flx-daemon`), CLI (`flxctl`), 14-Tool MCP & `flx-ffi`

- Exposes `heal.run`, `mesh.status`, `mesh.peers`, `mesh.expose`, `intent.connect`, `sysproxy.status`, and `sysproxy.restore` alongside Wave 1–4 RPCs over the `0600` UDS JSON-RPC 2.0 server, CLI subcommands (`flxctl heal`, `flxctl mesh`, `flxctl intent`, `flxctl sysproxy status|restore`), and 14 native stdio MCP tools (`flxctl mcp`), all enforcing fail-closed `parse_plane_context`, `UntrustedExternal` taint isolation, and authoritative `ControlPlane` audit versioning.

## 6. Wave 6A Real-World Interoperability, Anti-DPI, SysProxy Snapshot & TUN L3 Engine

- **Shadowsocks AEAD Lazy `resp_salt` Interop (`flx-proto/src/ss.rs`, `aead_stream.rs`)**: Defers reading the server's `resp_salt` into `AsyncRead::poll_read`, preventing deadlocks with standard Shadowsocks AEAD servers (shadowsocks-rust / shadowsocks-libev) that emit `resp_salt` only after receiving client request data.
- **Anti-SNI DPI TLS ClientHello Fragmentation & RFC 9460 ECH (`flx-proto/src/transport/{tls_fragment,ech}.rs`)**: `TlsFragmentStream` / `TlsFragmentTransport` detects outbound TLS Handshake (`0x16 0x03`) first packets and splits them across configurable TCP write chunks with optional inter-fragment delay, passing subsequent traffic and non-TLS streams through zero-copy. `parse_ech_config_list` parses RFC 9460 `ECHConfigList` payloads with strict L-007 bounds checks.
- **Full `build_proto_outbound` DNS & Transport Pipeline (`flx-proto/src/builder.rs`, `wg_outbound.rs`)**: Asynchronously resolves domain endpoints via `tokio::net::lookup_host` for Hysteria2, TUIC v5, and WireGuard; composes full VLESS pipelines (`tls_fragment` → `tls`/`reality`/`ech` → `ws`/`http_upgrade`/`xhttp` + `flow`).
- **Real OS System Proxy & Crash-Safe `0600` Snapshot (`flx-capture/src/sysproxy*.rs`)**: Read-only macOS `/usr/sbin/networksetup` probing (`probe_live()`), cross-platform macOS / Linux (`gsettings`) / Windows (`WinINet`) command generators and output parsers, atomic `0600` `ProxySnapshotFile` persistence before live mutation, and automatic graceful/crash restore (`flxctl sysproxy status|restore`, `flxctl daemon --sysproxy`).
- **Pure-Safe TUN L3 Packet Unpacker & OS Capability Probe (`flx-capture/src/tun_{packet,dispatch,os}.rs`)**: Zero-`unsafe` RFC 791 IPv4 (with IHL options) & RFC 8200 IPv6 (with extension headers) packet parser, RFC 1071 & pseudo-header checksums, Fake-IP reverse domain resolution, WireGuard/MASQUE/Mesh CGNAT L3 zero-unpack fast-path, synthetic TCP RST & ICMP/ICMPv6 Unreachable generation for `Reject`/`KillSwitch`, and truthful `CaptureMode::MixedFallback` downgrade when unprivileged.
- **Full-Stack Live E2E (`scripts/e2e-live-stack.sh` / `just e2e-live`)**: Zero-mock end-to-end verification of the Release `flxctl` binary & live daemon across 10 core chains (including live `flxctl relay` + `flxctl pair create/inspect` + SIGTERM graceful exit).

## 7. Wave 7 Relay+P2P Fusion, Zero-Storage Relay Hub & Tightened Lean Gates

- **One-Time Pairing URI (`flx-mesh/src/pairing.rs`)**: Generates and validates `flx://pair?relay=<url>&token=<base64url>&pub=<ed25519_hex>&exp=<unix_sec>` with strict URL/CRLF, entropy (>= 128-bit), Ed25519 pubkey, and expiry checks. Uses strict domain separation: display/audit emits `token_fingerprint = SHA-256("flx-pair-fingerprint:" || raw_token)`, clients authenticate via header/handshake-only `wire_auth = SHA-256("flx-relay-wire-auth:" || raw_token)`, and relay RAM stores only `server_verifier = SHA-256("flx-relay-verifier:" || wire_auth)` — eliminating Pass-the-Hash hijacking with zero disk writes.
- **Backpressure-Isolated Relay Hub + Priority Heartbeat + 30s Socket Resume Grace (`flx-mesh/src/{relay_state,relay_hub,relay}.rs`)**: Enforces `max_active_peers`, `max_sessions`, per-peer frame+byte data queue caps (64 frames / 1 MiB, drop-oldest on slow mobile consumers without stalling desktop readers), dedicated high-priority `PING`/`PONG`/`CONTROL` control channel, handshake/body Slowloris read timeouts (5s/10s) with `global_stop`/`peer_stop_rx` read cancellation, group-verifier + per-sender `FLXC` cache quotas, per-session (256 KiB) & global (4 MiB) resume cache byte caps, and deterministic expiry cleanup.
- **64-Frame Sliding Anti-Replay + Recipient/Reflection Binding (`flx-mesh/src/{replay,relay}.rs`)**: Per-`(src_tag, session_salt)` 64-bit sliding bitmap inside an LRU-evicted `ReplayWindowTable` checked prior to AEAD decryption and committed strictly after Poly1305 verification, plus mandatory `dst_tag == self.my_tag && src_tag != self.my_tag` validation against reflection/redirection.
- **Standalone CLI & Zero-Cost Self-Hosted Templates**: `flxctl relay --listen <addr> [--resume-grace-secs 30]` and offline `flxctl pair create|inspect`, paired with zero-npm `packaging/relay/cloudflare-worker/` (header-only verifier auth, BigInt 64-bit seqs, byte/session caps) and `< 5 MB` `FROM scratch` `packaging/relay/Dockerfile` (enforced by `verify-platform-shells.py`), plus tightened `<= 4.00 MB` Release binary redline in `scripts/bench-stage1.sh`.

## 8. Wave 11A Extensible Dialer Registry, Real AnyTLS v2 Data Plane & Anti-Drift Fine-Grained Routing

- **100-Year Pluggable Dialer Registry (`flx-core/src/outbound/dialer.rs`, `flx-proto/src/registry.rs`)**: `OutboundDialer` + `DialerRegistry` replace hardcoded protocol switch chains so contemporary protocols (`direct`, `reject`, `socks5`, `http_connect`, `anytls`, `vless`, `trojan`, `shadowsocks`, `shadowsocks_2022`, `hysteria2`, `tuic`, `wireguard`) and future plugins (`CryptoSuiteId::X25519MlKem1024Hybrid`, `CarrierKind::{RealtimeStream, NearFieldMesh, DelayTolerantBundle}`, `TransportPolymorph`) register and hot-swap cleanly without breaking the 9-crate DAG.
- **Pure-Rust AnyTLS v2 Multiplexed Client & Pool (`flx-proto/src/anytls*.rs`)**: Implements the `anytls-go` wire protocol (`sha256(password) + padding0_len + padding0`, 7-byte header `cmd(1B) + stream_id(4B BE) + data_len(2B BE)` across all 11 commands `0..=10`, SOCKS5 destination addressing, `cmdSYNACK` / `cmdPSH` / `cmdFIN` / `cmdWaste` / heartbeat, strict TLS verification by default with OS root CAs, idle-aware TLS session pooling, and full Clash YAML `anytls` field extraction). Wired directly into `MixedInbound` with zero silent fallback to `direct`.
- **Anti-Drift Auto-Region Policy Groups & Zero-Regex Rules Engine (`flx-core/src/routing/{service_packs,region,region_detect,process,rules_store}.rs`, `flx-daemon/src/handlers_wave11.rs`)**:
  - Region-pinned auto failover (`auto:US`, `auto:JP`, `auto:HK`, `auto:SG`, `auto:fastest`) selects the lowest-latency reachable node strictly inside the requested region and fails closed (HTTP 502 / SOCKS5 0x05) when the region has zero healthy nodes rather than drifting across regions.
  - Built-in zero-regex Service Packs (`gemini`, `openai`, `claude`, `tiktok`, `netflix`, `youtube`, `github`, `china_direct`), `AppProcess { name_or_bundle, include_children }` process-tree matching with safe local socket resolver abstraction, URL auto-stripping `DomainSuffix`, and `IpCidr`.
  - Independent atomic `0600` `rules.json` persistence survives subscription refetches and daemon restarts; exposed via `rules.list`, `rules.set`, and `rules.test` UDS JSON-RPC endpoints locked in `contracts/rpc-contract-vectors.json` under RSI #06 (L-017) zero-trust deserialization guards.

## 9. Wave 12A Zero-GPL Multi-Protocol Data Plane, Self-Evolving Adaptive Routing & RSI #09 Persistence

- **Mainstream Zero-GPL Data Plane (`flx-proto/src/{trojan,vless,vless_vision,ss,ss_aead,registry}.rs`)**: Real Trojan-over-TLS (`SHA-224(pw)` + SOCKS5 addr + `TlsTransport` with `PinnedCertVerifier` & `BootstrapResolver`), VLESS v0 over TCP/TLS/WS (`UUID` + response header stripping + fail-closed UUID validation), and Shadowsocks AEAD (`aes-256-gcm` / `chacha20-ietf-poly1305` via `ring::aead` + `EVP_BytesToKey` + `HKDF-SHA1("ss-subkey")` + lazy `resp_salt` + fail-closed cipher validation) registered in `DialerRegistry` and wired directly into `MixedInbound` with zero silent `direct` fallback and accurate `outbound_protocol` reporting in `connections.list`.
- **Self-Evolving Adaptive Scorer & Sleep-Wake Recovery (`flx-core/src/routing/adaptive*.rs`, `flx-capture/src/mixed_route.rs`, `flx-daemon/src/handlers_wave12.rs`)**:
  - Bounded (`<= 512` LRU) thread-safe `AdaptiveNodeScorer` tracks EMA RTT, decayed recent failure rate, consecutive failures, and a three-state circuit breaker (`Closed` -> `Open(cooldown)` -> single-probe `HalfOpen`), dynamically ranking `auto:<REGION>` / `auto:fastest` candidates.
  - `MixedInbound` automatically trips failed nodes on dial error and seamlessly fails over up to 3 hops strictly within the same region (zero cross-region drift, fail-closed when all in-region nodes are down).
  - `network.recover` (alias `heal.network_changed`) UDS RPC (locked in `contracts/rpc-contract-vectors.json` with `UntrustedExternal` taint guard) deterministically evicts stale `AnyTLS` pooled sessions, clears `BootstrapResolver::global()` DNS caches, and resets `Open` circuits to `HalfOpen`.
  - `nodes.test_latency` (`flx-daemon/src/latency.rs`, `flx-proto/src/transport/bootstrap_dns_tcp.rs`) reuses the shared `BootstrapResolver::global()` (`223.5.5.5:53` / `119.29.29.29:53` + SSRF-filtered system DNS, 120s preferred-IP & resolved-candidate cache) with concurrent multi-candidate TCP racing (`MAX_LATENCY_CONCURRENCY = 16`) so poisoned/blackhole IEPL IPs never stall node probes.
- **RSI #09 Anti-TOCTOU Dual-Generation Persistence (`flx-core/src/config/security.rs`, `routing/rules_store.rs`, `safety/state.rs`)**: CSPRNG-randomized sibling temp files with `OpenOptions::new().write(true).create_new(true).mode(0o600)`, symlink refusal, `sync_all()`, previous-generation `.bak` (`0600`) auto-recovery with explicit audit reporting, disk-first mutation (write failure never pollutes in-memory state), and read-time control-character sanitization.

## 10. Wave 13A Zero-GPL Hysteria2 QUIC, Shadowsocks-2022 & Single-Kernel Unified Anti-Leak DNS / Fake-IP Engine

- **Hardened Hysteria2 (QUIC) & Shadowsocks-2022 Data Plane (`flx-proto/src/{hysteria2*,ss2022*,quic_util,registry}.rs`)**:
  - Hysteria2 over `quinn` + `rustls` (`ring`, zero new external crates) enforces `PinnedCertVerifier` (`cert_sha256_pin`/`pin-sha256`), `BootstrapResolver` anti-DNS-pollution candidate failover, SNI, strict HTTP/3 `POST /auth` status `233` verification (CR/LF injection guard + constant-time server password check), `0x401` varint TCP framing, authenticated QUIC connection pooling with `clear_session_pool()` on `network.recover`, and fail-closed rejection (never silently degrades to `direct`).
  - Shadowsocks-2022 completes `2022-blake3-aes-256-gcm` and `2022-blake3-chacha20-poly1305` (strict base64 PSK validation, random 32B salt, BLAKE3 `"shadowsocks 2022 session subkey"`, 64-bit Unix timestamp anti-replay fixed header + variable header + AEAD chunk framing, 96-bit nonce fail-closed, `ReadPhase::Poisoned`, and `tokio::try_join!` immediate bilateral socket teardown on mid-stream tamper). `ShadowsocksDialer` automatically routes `2022-blake3-*` ciphers declared on Clash/Shadowrocket `type: ss` nodes to `Ss2022Outbound`.
- **Single-Kernel Unified Anti-Leak DNS & Fake-IP Engine (`flx-core/src/dns/{mod,types,cache,engine}.rs`, `flx-capture/src/mixed_route.rs`, `flx-daemon/src/handlers_wave13.rs`)**:
  - Resolves private Mesh (`*.flx.mesh`) and user intranet `custom_records` locally without ever hijacking them into Fake-IP (`tailscale#1543` DNS conflict immunity).
  - Bounded-LRU Fake-IP pool (`198.18.0.0/15`, default cap 4,096) allocates forward mappings for overseas domains and performs fast reverse-lookup inside `MixedInbound` to restore the true domain before evaluating fine-grained routing rules (`service_pack`, `DomainSuffix`, `AppProcess`).
  - Splits `china_direct` domestic upstreams vs overseas secure upstreams (skipping loopback/private suffixes to prevent resolution loops), flushes only the response cache on `network.recover` (preserving private records and Fake-IP consistency), and exposes RSI #06 Serialize-only `dns.resolve` & `dns.stats` UDS JSON-RPCs locked in `contracts/rpc-contract-vectors.json`.

## 11. Wave 13B FLX-100 Century Protocol Base (L3 Double Ratchet & Zero-Oracle / L4 Shaping & 3-Hop Onion / L5 GF(256) FEC)

- **L3 Continuous Double Ratchet & Zero-Oracle Probe Guard (`flx-mesh/src/ratchet*.rs`, `flx-proto/src/zero_oracle.rs`)**:
  - `StreamRatchet` pairs X25519 DH epoch stepping (every `rekey_interval_frames = 256` frames or explicit trigger) with BLAKE3 chained KDFs, per-frame ChaCha20-Poly1305 AEAD, 64-frame sliding anti-replay, immediate `zeroize::Zeroize` key erasure, fail-closed 96-bit nonce overflow (`NonceCounter96`), and header-negotiated `CryptoSuiteId` (`X25519ChaCha20Blake3` default + `X25519MlKem1024Hybrid` post-quantum evolution slot).
  - `ZeroOracleProbeGuard` authenticates handshakes via constant-time keyed BLAKE3 + `constant_time_eq_32` with bounded replay nonce caching, deflecting every unknown, malformed, expired, replayed, or bad-MAC probe uniformly via `SilentDrop` or `LegitFallback` with zero protocol-distinguishing error codes.
- **L4 Traffic Shaping & 3-Hop Separation-of-Powers Onion Router (`flx-proto/src/shaping.rs`, `flx-mesh/src/onion*.rs`)**:
  - `PacketShaper` pads arbitrary payloads into safe MTU / power-of-2 buckets (`256 / 512 / 1024 / 1400` B) using OS CSPRNG padding with lossless L-007 bounds-checked unpacking, paired with `TimingPacer` (Deterministic & bounded Poisson inter-packet intervals).
  - `OnionRouter` wraps and peels 1–3 hop (`Entry -> Relay -> Exit`) circuits with independent per-hop ephemeral X25519 keys, BLAKE3 layer keys, and recipient-bound ChaCha20-Poly1305 AEAD (zero disk writes, reflection rejection, and single-byte tamper detection).
- **L5 Pure-Rust Zero-Dep GF(256) Cauchy FEC Engine (`flx-mesh/src/fec*.rs`)**:
  - `FecBlockEncoder` / `FecBlockDecoder` encode logical blocks over GF(2^8) (`0x11D`) into `k` data + `m` Cauchy parity shards (default `k=4, m=2` tolerating 33% loss / an entire severed path) with zero-retransmit reconstruction, BLAKE3 block integrity verification, honest `InsufficientShards` errors above `m` losses, and bounded LRU in-flight block caching against fragment DoS.
- **WireGuard `DialerRegistry` Hardening & `privacy.posture` RPC (`flx-proto/src/{wg_outbound,registry}.rs`, `flx-daemon/src/handlers_wave13.rs`, `contracts/rpc-contract-vectors.json`)**:
  - `WireGuardOutbound::from_node` enforces non-zero 32-byte key validation, AmneziaWG parameter parsing, key zeroization on drop, and fail-closed registration (`wireguard`, `wg`, `amnezia_wg`, `awg`) with zero silent downgrade to `direct`.
  - Read-only `privacy.posture` UDS RPC exposes an RSI #06 Serialize-only `PrivacyPostureSnapshot` locked 1:1 in `contracts/rpc-contract-vectors.json`.

## 12. Wave 14A Subscription-Userinfo, Sensitive Direct Protection & Public Wi-Fi Auto-Guard

- **Subscription Quota/Expiry (`Subscription-Userinfo`) & Single-Group Refresh (`flx-core/src/config/subscription.rs`, `flx-daemon/src/{sub_fetch,handlers_sub}.rs`)**:
  - `sub.fetch` parses case-insensitive, order-independent `Subscription-Userinfo: upload=X; download=Y; total=Z; expire=T` response headers with strict `u64` overflow/malformed checks (silently returning `None` on mismatch).
  - Bounded `SubscriptionMeta` (`<= 64` groups) persists atomically (`0600` + validated `.bak` recovery, RSI #09) in sibling `subscriptions.json`; read-only `sub.list` and `sub.fetch`/`sub.refresh` responses emit exclusively `SubscriptionMetaView` (`Serialize`-only, RSI #06) exposing `url_host` only with zero URL path or query-token leakage.
  - Strict Human-only `sub.refresh` refreshes a single group's nodes and quota while preserving all other groups and all independent `rules.json` user rules.
- **Built-In Sensitive Direct Protection Pack (`flx-core/src/routing/{service_packs,mod}.rs`, `flx-core/src/dns/engine.rs`)**:
  - Adds built-in `sensitive_direct` service pack covering major banking, payment, government, local gateway/mDNS domains and RFC1918/link-local/ULA/mDNS CIDRs (excluding loopback, which remains unconditionally pinned).
  - Enabled as a built-in fallback rule (`builtin:sensitive_direct` -> `"direct"`) in `rule` mode and extensible via `rules.set`, with explicit `matched_source` attribution in `rules.test` and zero Fake-IP hijacking in `UnifiedDnsEngine`.
- **Deterministic Public Wi-Fi Auto-Guard (`flx-core/src/routing/{wifi_guard,wifi_guard_persist}.rs`, `flx-daemon/src/handlers_wifi_guard.rs`)**:
  - `WifiGuardPolicy` tracks bounded `trusted_ssids` (`<= 64`), `enabled`, and `untrusted_action` (`auto:*`, node, or `keep_current`; refuses `"reject"`), persisting config via RSI #09 `0600` + `.bak` while strictly isolating runtime state via `#[serde(skip)]` (RSI #10).
  - Exposed via Human-only `wifi.guard` / `network.wifi_status` (fail-closed `parse_plane_context` & `UntrustedExternal` rejection, L-010): switches to the protected outbound on unknown public Wi-Fi, automatically restores prior outbound/mode on trusted Wi-Fi, honors Captive Portal anti-self-lockout bypass (`captive_portal_safe: true`), and guarantees zero side effects on `dry_run: true`.
  - All new RPCs (`sub.list`, `sub.refresh`, `wifi.guard`) and enums (`WifiTrustState`, `WifiGuardDecisionKind`) are locked in `contracts/rpc-contract-vectors.json`.

## 13. Wave 15A Sovereign Wireless Transfer Engine (`sovereign.transfer.v1`), Dynamic Port-0 Discovery & One-Time PIN Web Share

- **Authoritative Cross-Repo Transfer Contract SSOT (`contracts/transfer-contract-vectors.json`, `flx-mesh/src/transfer/{contract,bitmap,manifest_io,path_guard,error}.rs`)**:
  - Exports `sovereign.transfer.v1` positive/negative test vectors, deterministic 6 MiB BLAKE3 Merkle root anchor, compact base64url-no-pad `ChunkBitmap` rules (strict trailing-zero padding check), discrete chunk sizes (`1 MiB / 2 MiB default / 4 MiB`), carriers (`lan_wifi`, `mesh_p2p` / alias `wan_mesh`, `mesh_relay`, `usb_mgo` / alias `wired_usb`, `web_share`), and `Bulk` default QoS class for direct byte-level parity with `mgo` and `sen`.
  - Fail-closed `validate_safe_rel_path` + `resolve_confined_path` + `open_regular_file_nofollow` block path traversal (`../`), absolute/drive paths, backslashes, control/NUL chars, Unicode BiDi overrides (`U+202E`, `U+2066..=U+2069`, etc.), and live/dangling symlinks; authoritative domain types derive `Serialize` only (RSI #06) while `UntrustedTransferManifestDto` rejects forged trust booleans and `UntrustedExternal`.
- **High-Speed Multi-Lane Streaming Engine & RSI #09 `.flxpart` Storage (`flx-mesh/src/transfer/{storage,storage_io,qos_arbiter,wire,engine}.rs`)**:
  - Streams files over 2–4 parallel chunk lanes using 256 KiB slices (`< 2 MiB` active buffer, strictly `< 8 MB` RAM) with lock-free atomic `TransferQosArbiter` preemption so `Bulk` yields immediately to `ControlTunnel`, `Signaling`, and `RealtimeAv`.
  - Two-phase `.mgo_flx_<transfer_id>.flxpart` (`create_new` + `0600` + `O_NOFOLLOW`) + `.meta.json` (`.bak` RSI #09 recovery) supports mid-transfer resume and cross-carrier handoff (`usb_mgo` -> `lan_wifi` / `mesh_p2p`), 0-byte instant skip for already-verified targets, full streaming BLAKE3 verification, `mtime_unix_ms` restoration, `fsync`, and atomic `rename`.
- **Dynamic Port-0 LAN Discovery & Default-OFF Self-Destructing `< 15 KB` Web Share (`flx-mesh/src/discovery.rs`, `flx-daemon/src/{web_share*,transfer_runtime,handlers_transfer,handlers_web_share}.rs`)**:
  - Transfer listeners bind OS-assigned port `0` (eliminating `53317` port collisions; loopback-only default in Wave 15A with QUIC/TLS + `PinnedCertVerifier` mTLS for LAN/WAN carriers scheduled for Wave 15B) and advertise via bounded (`<= 512 B`) UDP multicast announcements enforced by pre-eviction per-IP/global PPS rate limits, anti-cross-IP `node_id` hijack refusal, and per-IP (`<= 4`) / global (`<= 128`) peer caps.
  - On-demand Web Share is disabled by default; Human-only `transfer.web_share` binds dynamic port `0` (loopback default; explicit `bind_lan: true` reports `transport_security: "lan_ephemeral_pin_http"`) with `< 15 KB` zero-dependency inline HTML/JS, rejection-sampled 6-digit one-time PIN stored only as a domain-separated SHA-256 verifier (`constant_time_eq`, redacted `fmt::Debug`, zeroized on destruct, zero plaintext in audit/status), atomic 5-attempt lockout circuit-breaker, auth-gated idle extension + hard deadline, RAII `.flxpart` cleanup, and immediate port destruction after 1 transfer or 60s idle timeout.
  - Exposes `transfer.offer`, `transfer.resume`, `transfer.web_share`, and `transfer.status` UDS JSON-RPCs locked in `contracts/rpc-contract-vectors.json`, enforcing L-010 taint rejection and RSI #10 (forbids bare host `local_path` reads; `dry_run: true` preserves active PINs and state; `#[serde(skip)]` isolates ephemeral handles).

## 14. Wave 15B-Core Subscription Management, Anti-Pollution `sub.fetch`, Placeholder Demotion & Bounded `heal.run`

- **Human-Only Subscription Removal (`sub.remove`, `flx-core/src/safety/sub_ops.rs`, `flx-daemon/src/handlers_sub_remove.rs`, `contracts/rpc-contract-vectors.json`)**:
  - Strictly rejects AI actors and `UntrustedExternal` callers (L-010). Supports deleting a named subscription group (metadata in `subscriptions.json` + optional node deletion via `remove_nodes`, default `true`) and cleaning ungrouped manual/imported nodes (`group: ""`) while unconditionally protecting built-in `direct`/`reject`.
  - Uses RSI #09/#12 memory snapshot -> atomic `0600` `O_NOFOLLOW` `.bak` writes -> automatic rollback of `subscriptions.json` on `profile.json` commit failure, and safely switches `selected_outbound` to the first remaining real (non-placeholder) node or `"direct"` if the active outbound was deleted.
- **Direct Anti-Pollution `BootstrapResolver` in `sub.fetch` & Precise Error Splitting (`flx-daemon/src/{sub_fetch,sub_parse}.rs`, `flx-i18n/src/keys.rs`, `locales/*.json`)**:
  - `resolve_subscription_ips_with_resolver` queries `BootstrapResolver::global()` (`223.5.5.5:53` / `119.29.29.29:53`) before falling back to SSRF-filtered system DNS, filtering out local Fake-IP (`198.18.0.0/15`) and non-global IPs while preserving `http://` + `https://` support and full hop-by-hop redirect SSRF guards.
  - Splits DNS failure (`err.sub_dns_failed`), fetch timeout (`err.sub_fetch_timeout`), HTTP non-2xx (`err.sub_http_error`), SSRF block (`err.sub_ssrf_blocked`), and transport error (`err.sub_fetch_failed`) across all 26 locale packs (with zero external client brand names enforced by `flx-i18n` gates), eliminating misleading `err.invalid_argument` diagnostics on transient network jitter.
- **Airport Info Placeholder Detection & Auto-Demotion (`flx-core/src/config/placeholder.rs`, `flx-core/src/routing/{region,adaptive_region}.rs`, `flx-daemon/src/handlers_wave10.rs`)**:
  - Unified `is_info_placeholder_node(node)` flags loopback/unspecified/Fake-IP dummy servers (`127.0.0.0/8`, `::1`, `0.0.0.0`, `198.18.0.0/15`) and airport announcement names (`Traffic Reset`, `Expire Date`, `GB |`, `剩余流量`, `套餐到期`, etc.), surfacing read-only `is_info_node: bool` on `OutboundNodeView` (`Serialize`-only) and automatically skipping/demoting placeholders in `auto:fastest`, `auto:<REGION>`, `nodes.test_latency`, `intent.connect`, and default fallback selection.
- **Bounded `heal.run` Candidates & Wall-Clock Budget (`flx-daemon/src/handlers_wave{5,6}.rs`, `flx-heal/src/engine.rs`)**:
  - Default `heal.run` caps profile candidates at `MAX_DEFAULT_HEAL_CANDIDATES = 8` real (non-placeholder) nodes (prioritizing `selected_outbound` and lowest recent RTT) under a bounded `HealRequest::total_budget` (`<= 8s`), preventing UDS client read timeouts on 395+ node subscriptions.
- **Single-Dispatcher `flxctl` Binary Slimming (`flx-daemon/src/handlers.rs`, `flx-core`)**:
  - Boxing the public `dispatch_rpc_with_runtime` boundary eliminates cross-crate async state-machine duplication between `flx-daemon` and `flx-cli`, while unifying persistence loaders on `serde_json::from_slice` removes duplicate `StrRead` deserializer instantiations.

## 15. Wave 16A Four-Layer Flexible Rules Kernel (`flx-core`, `flx-capture`, `flx-daemon`)

- **Fine-Grained Endpoint & Process+Target Matchers (`flx-core/src/routing/{endpoint,compiled_expr,rules_store,rules_dto}.rs`)**:
  - Backward-compatibly extends `UserRuleCondition` / `RuleExpr` with `ApiEndpoint { host, port, path_prefix }` (strict canonical host extraction, port `1..=65535`, traversal/backslash/control-char rejection, zero-regex O(n) segment-boundary path prefix matching) and `ProcessAndTarget { process, target_host }` (routing different processes calling the exact same API to different outbounds).
  - Wires `RouteQuery.port` and `RouteQuery.path` directly through both `rules.test` and live `MixedInbound` (`flx-capture/src/mixed_{route,handlers}.rs`).
- **Per-Node Exclusive Policies (`NodePolicy`, `flx-core/src/routing/{node_policy,rules_persist}.rs`)**:
  - Adds `NodePolicy` keyed by `node_name` (`mode_override`: `follow_global | force_global | rule_only`, `allow_only` whitelist preventing background apps from stealing a dedicated node's traffic, and `direct_bypass` exceptions) stored backward-compatibly inside `rules.json` under RSI #09/#12 (`0600`, `O_NOFOLLOW`, validated `.bak`, pre-read OOM guard) so legacy v1 `rules.json` files load losslessly.
- **Deterministic 4-Layer Decision Chain & Transparent Attribution (`flx-core/src/routing/engine.rs`, `flx-core/src/safety/{node_policy_ops,pins_witness}.rs`)**:
  - Evaluates traffic strictly in order: **Layer 0** `anti_self_lockout` (unconditional loopback direct + pinned LLM immunity across `NodePolicy`, AI overlay, and `reject` rules with endpoint/process witness checking) → **Layer 1** `node_policy` (`direct_bypass` / `allow_only` / `mode_override` on active node) → **Layer 2** `user_rule` (user drag-ordered `UserRouteRule` + ephemeral leases) → **Layer 3** `global_default` (`builtin:sensitive_direct` → `builtin:china_direct` → global `Rule|Global|Direct` + default outbound).
  - Returns RSI #06 Serialize-only `matched_layer` (`anti_self_lockout | node_policy | user_rule | global_default`) and `matched_rule_id` in `RouteDecision` and `rules.test`.
- **Human-Only RPC Extensions (`flx-daemon/src/handlers_wave{11,16}.rs`, `contracts/rpc-contract-vectors.json`)**:
  - Backward-compatibly extends `rules.list` (`node_policies`), `rules.set` (`toggle`, `reorder`, `set_node_policy`, `delete_node_policy`, `set_node_policies`, `api_endpoint`, `process_and_target`), and `rules.test` (`port`, `path`, `node_name`, `matched_layer`, `matched_rule_id`) while preserving strict Human-only and L-010 `UntrustedExternal` fail-closed guards.

## 16. Wave 17A VLESS-REALITY, Pluggable Transport Matrix, Zero-Config P2P Traversal & RSI #16 Transfer Hardening

- **Pluggable Transport Matrix & VLESS-REALITY (`flx-proto/src/transport/{ws*,http_upgrade,xhttp,grpc,reality*}.rs`, `flx-proto/src/{builder,registry*,vmess_outbound,vmess_server,tuic*}.rs`)**:
  - Composable `TCP -> [TlsFragment] -> [REALITY | TLS] -> [WebSocket (+headers+EarlyData ?ed=) | HTTPUpgrade (+headers) | gRPC (Hunk protobuf + serviceName) | XHTTP (SplitHTTP)]` pipeline mountable under any stream outbound (`VLESS`, `VMess AEAD`, `Trojan`, `AnyTLS`, `Shadowsocks`, `Shadowsocks-2022`) with CR/LF injection protection.
  - Pure-Rust VLESS-REALITY (`x25519-dalek` + `ring` HKDF-SHA256 + AES-256-GCM authenticated 32-byte Session ID) with TLS ClientHello fingerprint profiles (`chrome`/`safari`/`firefox`/`ios`/`random`), `vless://...security=reality&pbk=...&sid=...&fp=...` URI + Clash YAML `reality-opts` / `ws-opts` / `grpc-opts` / `xhttp-opts` + Sing-box JSON parsing, and strict fail-closed validation on invalid/mismatched `pbk`/`sid`/`sni`/`fp`.
  - Registers `VmessDialer` (VMess AEAD client/server) alongside pooled `TuicOutbound` / `TuicDialer` (supporting both Clash `uuid`+`password` and `tuic://uuid:password@host:port`) into `DialerRegistry` and `MixedInbound`.
- **Direct WireGuard / AmneziaWG `.conf` Import & Strict Secret Redaction (`flx-core/src/config/{wg_quick,wg_amnezia,security,legacy}.rs`, `flx-daemon/src/sub_parse.rs`)**:
  - Losslessly imports standard WireGuard & AmneziaWG `.conf` (`[Interface]` + `[Peer]` including `PrivateKey`, `Address`, `DNS`, `MTU`, `PublicKey`, `PresharedKey`, `Endpoint`, `AllowedIPs`, `PersistentKeepalive`, `Jc`/`Jmin`/`Jmax`/`S1`/`S2`/`H1`–`H4`) directly into dialable `OutboundNode`s (`WireGuardDialer.build`) while enforcing custom redacted `fmt::Debug` on `OutboundNode`/`WgQuickInterface`/`WgQuickPeer` and redacted `ImportReport` JSON serialization.
- **4-Tier Cross-Border Zero-Config P2P Traversal (`flx-mesh/src/{stun_client,relay_pool,zero_config}.rs`, `flx-daemon/src/handlers_pair.rs`, `flx-cli/src/cmd_wave7.rs`)**:
  - `ZeroConfigConnector` cascades automatically across **Tier 1** (same-LAN dynamic-port UDP discovery), **Tier 2** (global IPv6 direct first + RFC 6886 NAT-PMP / UPnP SSDP port-mapping probe), **Tier 3** (built-in global multi-region public STUN clusters + Cone/Symmetric/UdpBlocked NAT classification + concurrent bidirectional UDP hole punching), and **Tier 4** (`RelayPool` combining trust-circle public nodes and built-in default public relays, allowing zero-config `pair.create` with no manual relay URL).
- **RSI #16 `sovereign.transfer.v1` Symmetric Security Hardening (`flx-mesh/src/transfer/{path_guard,storage,wire,wire_sessions,contract}.rs`, `contracts/*.json`)**:
  - Isolates staging (`.flxpart`/`.meta.json`) and landed files per `owner_actor` (`<dest_root>/actor_<hash>/...`) to block cross-tenant overwrites and 0-byte instant-skip existence probing; re-verifies ALL ancestor directories contain zero symlinks immediately before atomic `rename`.
  - Forces strictly all-zero bitmaps on newly created `.flxpart` files (clearing stale `.meta.json`/`.bak`), strictly recomputes BLAKE3 Merkle root from actual on-disk bytes during `finalize()`, atomically inserts `SessionSlot::Reserving` under lock in `offer_transfer` before reading hash batches or touching disk, and holds `SessionSlot::Finalizing` (`TransferState::Finalizing`) across `.await` to block concurrent cancel and duplicate offer races.

## 17. Wave 18A-Core Sovereign Permanent Pairing, 3-State Mesh Lifecycle, Subscription Sharing, Cross-OS Firewall Diagnosis & Transparent TUN UDP/QUIC + GeoIP/GeoSite Hot-Reload

- **One-Device-One-Permanent-Code, First-Time Human Approval & 3-State Mesh Lifecycle (`flx-mesh/src/sovereign/{mod,types,codec,persist,lifecycle}.rs`, `flx-daemon/src/{handlers_pair,handlers_wave18_pair,handlers_wave18_mesh,wave18_state}.rs`)**:
  - Persists the local device's permanent Ed25519 identity seed and permanent pairing credential in `mesh-sovereign.json` via RSI #09 `0600` `O_NOFOLLOW` `.bak` atomic storage (redacted `Debug`, zeroized on drop). Default `pair.create` exports all 3 equivalent non-expiring forms (`pair_link` `flx://pair?...`, `qr_payload` `flx://pair/qr?...`, and unambiguous `FLX-XXXX-XXXX` `short_code`).
  - Human-only `pair.regenerate` rotates the pairing token/short code and invalidates old codes & stale unapproved requests without touching any already-trusted peers.
  - First-time pairing via `pair.request` enters `PendingApproval` and NEVER grants mesh/liquid/egress access until explicitly approved by Human-only `pair.approve` (or dismissed via `pair.reject`, inspectable via `pair.pending`).
  - Full 3-state peer lifecycle enforced under Human-only + L-010 `UntrustedExternal` guards: `mesh.disconnect` immediately severs live data & Liquid Mesh egress borrow while preserving the permanent trust record (`Disconnected`); `mesh.reconnect` restores `Connected` state with zero re-scanning; `mesh.forget` revokes the trust key, clears live mesh/liquid/ACL entries, and revokes all shared subscription grants.
- **Sovereign Subscription Sharing & Approval (`flx-core/src/sub_share/{mod,types,io}.rs`, `flx-daemon/src/handlers_wave18_sub_share.rs`)**:
  - Tracks per-peer `is_own_device: bool` (own devices are auto-sync eligible; other paired devices default to NO sync and require owner approval).
  - `mesh.sub_summaries` emits strictly RSI #06 `Serialize`-only `{ group, node_count, auto_sync_eligible, shared_mode }` with zero URL, host, token, or password leakage.
  - `mesh.sub_sync_request`, Human-only `mesh.sub_sync_respond` (`nodes_only` strictly strips original subscription URL/Token/credentials; `full` delivers a nonce-randomized authenticated encrypted sync bundle; `reject` denies), and Human-only `mesh.sub_sync_revoke` (instant revocation + delivered-record cleanup) persist atomically in `mesh-sub-shares.json` (`0600` `.bak`).
- **Cross-OS Read-Only Firewall Diagnosis & Recheck Loop (`flx-heal/src/firewall.rs`, `flx-daemon/src/handlers_wave18_fw_geo.rs`, `flx-i18n/src/keys.rs`, `locales/*.json`)**:
  - `firewall.diagnose` and `firewall.recheck` classify `macos`, `windows`, `linux`, `ios`, `android`, and `harmonyos` strictly read-only (never mutating host firewalls or `networksetup`), returning RSI #06 `Serialize`-only `status` (`open | blocked | unknown`), `supports_one_click_fix`, OS `settings_deep_link` (e.g. macOS `x-apple.systempreferences:com.apple.Network-Settings.extension`), and 1–3 localized guidance steps across all 26 locale packs with zero hardcoded English and zero competitor brand names.
- **Transparent TUN IPv4/IPv6 UDP/QUIC Forwarding, Anti-Loop Guard & Verified GeoIP/GeoSite Hot-Reload (`flx-capture/src/{tun_dispatch,tun_udp,tun_transparent}.rs`, `flx-core/src/routing/{geosite,geosite_io}.rs`)**:
  - Pure-safe `TunLoopGuard` blocks fwmark, TTL/hop-limit `<= 1`, loopback, multicast, broadcast, and protected outbound IPs/endpoints from looping back into TUN; `inspect_quic_long_header` and `TunTransparentEngine` classify and route IPv4/IPv6 non-HTTP TCP and UDP/QUIC packets through `RoutingEngine` when privileged (`CaptureMode::TunActive`) and deterministically degrade to `CaptureMode::MixedFallback` when unprivileged.
  - `GeoPackStore` & `rules.geosite_status` verify canonical SHA-256 digests, enforce pre-read `meta.len() <= 8 MiB` OOM bounds via `O_NOFOLLOW`, and hot-swap atomically with `0600` `.bak` recovery.

## 18. Wave 21 RSI #22 Hardening, Multi-Subscription `AutoQuarantine` & `DnsHealthWatchdog`

- **RSI #22 Audit Remediation (`flx-daemon`, `flx-mesh`, `flx-core`, macOS, Router WebUI, Browser Extension, OpenWrt)**:
  - `sub_fetch.rs` passes subscription URLs via `curl -q ... -K -` stdin pipe (rejecting `"`, `\`, `\r`, `\n`, `\0`) instead of process `argv`, eliminating `ps aux` token leakage.
  - `sovereign.transfer.v1` wire server enforces `is_valid_identifier_slug` + `owned_tid` on `FRAME_FINALIZE`, hoists `owner_actor` into `SessionSlot` metadata for synchronous outer-lock authorization (removing `try_lock()` fail-open), returns uniform `NOT_FOUND` across tenants, and passes `owned_actor` on own-connection `FRAME_CANCEL`.
  - Web Share `verify_and_consume_pin` runs constant-time PIN comparison before checking `g.consumed`, eliminating the unauthenticated `410 Gone` consumption-state oracle.
  - `pair.approve`/`pair.reject` distinguish `request_id` (`is_valid_identifier_slug`) from `peer_id` (`is_valid_peer_id`, allowing `flx://peer/<64-hex>`); `pair.inspect` enforces `parse_plane_context` and rejects `untrusted_external`.
  - `AdaptiveNodeScorer` guards NaN/Inf via `is_finite()`, caps cooldown additions with `checked_add(cooldown.min(86400s))`, and filters placeholders in lock-poison fallback; `vmess://` fails closed on invalid `{...}` JSON without URI fallback; `DaemonClient` uses `parse_strict_json_str`; Router WebUI & Extension consume `Escape` with `e.preventDefault(); e.stopPropagation();` and null-prototype maps; macOS `GlobalLocaleStore` is `@MainActor`-isolated with off-main discovery/manifest loading and seamless 26-pack switching; `EmbeddedDaemonManager` guards fast-quit `isStopped` races around `proc.run()`.
- **Multi-Subscription `AutoQuarantine` (`flx-core/src/routing/auto_quarantine.rs`, `adaptive*.rs`)**:
  - Automatically quarantines nodes exceeding consecutive failure or EWMA jitter thresholds with exponential backoff cooldowns, skipping them from default outbound selection and `auto:fastest` / `auto:<REGION>` pools until cooldown expiry enables single-probe `HalfOpen` recovery.
  - Exposes read-only `quarantined_count`, `healthy_count`, and per-group `MultiSubscriptionHealthSummary` via `status`, `sub.list`, and `heal.status`.
- **Smart DNS / Fake-IP Self-Healing Watchdog (`flx-core/src/dns/watchdog.rs`, `engine.rs`, `flx-daemon/src/handlers_wave{5,6,12,13}.rs`)**:
  - Zero-dependency `DnsHealthWatchdog` detects upstream DNS timeouts, bogon/poisoned public answers, and Fake-IP (`198.18.0.0/15`) loopback pollution, automatically switching `UnifiedDnsEngine` upstreams to clean bootstrap resolvers (`FallbackBootstrap`) and returning to primary upstreams (`Healthy`) after clean recovery probes (`ProbingRecovery`).
  - Exposed read-only in `status`, `heal.status`, and `dns.stats`, and tucked strictly inside macOS **Settings → Advanced** (collapsed by default; zero jargon or permanent noise on the main window).

## 19. Wave 22 RSI #23 Hardening & Proxy Rule / Subscription Conflict Self-Diagnostics

- **RSI #23 Hardening (6 P1 + 6 P2 cleared across Rust core/daemon/mesh/CLI/FFI & macOS Swift)**:
  - `AdaptiveNodeScorer` adds a last-resort bounded single-probe fallback (`select_last_resort_candidate`) when all non-placeholder candidates are quarantined/circuit-open (earliest `cooldown_until` → fewest `quarantine_strikes` → lowest `fallback_rtt_ms` → name; strictly excludes placeholders, never downgrades to `direct` or crosses regions), clears `quarantine_reason` / `quarantine_strikes` / `ema_jitter_ms` in `reset_for_network_recovery` and `HalfOpen` recovery, and distinguishes `circuit_open_count` from `quarantined_count` in `MultiSubscriptionHealthSummary`.
  - `DnsHealthWatchdog` unwraps IPv4-mapped IPv6 (`to_ipv4_mapped()`) before checking Fake-IP & bogon ranges (`100.64.0.0/10`, `0.0.0.0/8`, `240.0.0.0/4`, `fec0::/10`), clamps cooldown to `>= 1s`, falls back to primary when bootstrap is empty, increments `fallback_switches` on `ProbingRecovery` failure, keeps `UnifiedDnsEngine` `OverseasSecure` fallback strictly on encrypted DoH/DoT/DoQ upstreams (zero plaintext domestic UDP downgrade), and wires `DnsClient::with_watchdog`.
  - Tokio graceful shutdown 4-piece hardening: `rt.shutdown_timeout(500ms)` in `flx-cli` and `flx-ffi` (with `FlxEngine::shutdown` + `Drop` closing `transfer.shutdown().await`), `tokio::sync::watch::channel(false)` propagation into `flx-daemon` UDS, `web_share`, `sovereign.transfer.v1` wire, `isolated_proxy`, and `flxctl mcp` loops, plus `Drop` abort on `LocalStunServer`.
  - `sub_fetch` passes `curl -g`, rejects all ASCII control bytes `< 0x20` & `0x7f`, and enforces a 2s checked timeout on `stdin` config delivery; `wire_sessions` gates finalize on an atomic `in_flight` counter + `Arc::ptr_eq` eviction safety instead of `Arc::strong_count`.
  - macOS Swift hardening: `EmbeddedDaemonManager` serializes concurrent `start()` via `isStarting`, distinguishes transient failure cleanup from explicit `stop()`, clears `readabilityHandler` on EOF, defaults startup timeout to 3.0s with bounded `TerminateAndSpawn` self-heal retries in `EmbeddedDaemonHolder`; `GlobalLocaleStore.activeLocale` is strictly read-only without mutating `@Published loadedPacks` or cancelling background prewarm to decompress LZMA on `@MainActor`, and `loadPackIfAvailable` validates via `BCP47Resolver.canonicalize`; `SystemNetworkWakeObserver` registers `NSWorkspace` outside `stateLock`; `ActiveOffscreenWindow` overrides `constrainFrameRect` and ObjC/Vision/app-scan loops run inside `autoreleasepool`.
- **Proxy Rule & Subscription Conflict Self-Diagnostics (`flx-core/src/routing/conflict_diag*.rs`, `flx-daemon/src/handlers_wave22_diag.rs`)**:
  - Pure-Rust zero-dependency `RuleAndSubDiagnostics` detects shadowed rules (domain/wildcard, API endpoint, app process, CIDR containment, service pack), exact duplicate rules, dangling/degraded targets (missing node, empty region, placeholder/quarantined/failed target), duplicate subscription URLs (strictly redacted to `url_host`, zero URL token leakage), zero-valid-node subscriptions, and cross-subscription duplicate node names, with actionable remediation advice.
  - Exposed via read-only `diagnostics.conflicts` JSON-RPC 2.0 endpoint and embedded backward-compatibly as `conflict_summary` in `heal.status`.

## 20. Wave 28 North-Star Sovereign Connectivity Closure (`ori` CRDT E2EE Sync, 4-Lane QoS WFQ, Hybrid PQ X25519+ML-KEM-768 & Multipath Zero-Drop Failover)

- **Zero-Relay-Plaintext `ori` CRDT Sync (`crates/flx-mesh/src/ori_crdt_sync/`, `contracts/ori-crdt-sync-vectors.json`)**:
  - Entry-level LWW-Element-Set + HLC (`(physical_ms, logical, node_id)`) conflict-free sync engine spanning `clipboard_history`, `personal_lexicon`, and `sovereign_vault` (ciphertext-only AEAD payload + `zeroize` memory scrubbing).
  - `OriSyncFrame` (`ori.crdt.sync.v1`) + `OriSyncChannel` enforce ChaCha20-Poly1305 AEAD, keyed BLAKE3 MAC, pseudonymized `owner_tag`, `owner_actor` tenant isolation, monotonic `epoch` + sliding `ReplayWindow`, and 0ms human pause/revoke preemption over AI writes.
  - Authoritative contract vectors at `contracts/ori-crdt-sync-vectors.json` verified byte-for-byte for cross-repo parity with `ori`.
- **Four-Lane Strict-Priority + Anti-Starvation WFQ QoS (`crates/flx-mesh/src/qos.rs`, `qos_lanes.rs`)**:
  - Strict lane order `Signaling` > `ControlTunnel` (`mgo`) > `RealtimeAv` (`mgo`) > `SpatialSensor` (`sen` 1D-4D) > `BulkTransfer` (`sovereign.transfer.v1`), with isolated drop-oldest rings for `RealtimeAv` and `SpatialSensor`, anti-starvation WFQ deficit credits, per-lane microsecond P99 telemetry, and zero-drift verification against `contracts/transfer-contract-vectors.json`.
- **Hybrid Post-Quantum Handshake & Zero-Drop Multipath Failover (`crates/flx-proto/src/hybrid_pq/`, `crates/flx-mesh/src/multipath*.rs`)**:
  - Pure-Rust Apache-2.0 FIPS 203 ML-KEM-768 (`PureRustMlKem768` + `MlKem768Provider` trait, FO implicit rejection) paired with real X25519 ECDH and transcript-bound HKDF-BLAKE3 derivation in `HybridPqHandshake`, forbidding silent downgrade.
  - `MultipathSession` + `MultipathReceiver` maintain simultaneous primary + hot-standby paths (Wi-Fi/5G, Direct/Relay), failing over in sub-millisecond time on `> 150ms` primary timeout or consecutive packet loss while preserving exact `session_id`, monotonic `seq` continuity, and zero-drop inflight retransmission. See [ADR 0007](../adr/0007-wave28-ori-crdt-qos-pq-multipath.md).

## 21. Wave 33 L1 `flx-link-core` Zero-UI Reuse Boundary & `sovereign.feedback.v1` Contract Vectors

- **Zero-UI L1 Reuse Facade (`crates/flx-mesh/src/link_core.rs`, `crates/flx-daemon/src/link_core.rs`, `docs/integration/flx-link-core-jvs-v0.1.md`)**:
  - Exports compile-time zero-UI L1 primitives (`flx_mesh::link_core::{identity, channel, transfer, crdt_sync, circle}`) and runtime `0600` UDS discovery/health client (`flx_daemon::link_core::LinkCoreClient`, strict `0600` symlink-free capability token loader, `probe_health`, and typed `sovereign.*` / `circle.*` / `transfer.*` / `feedback.*` calls) without adding external crates or altering the 9-crate DAG.
- **Authoritative `sovereign.feedback.v1` Contract Vectors (`contracts/feedback-contract-vectors.json`)**:
  - Locks constants, enums, 3-route submission anchors (`anonymous_relay`, `github`, `mailto`), deterministic before/after redaction samples, UTF-8 CJK non-panic truncation vectors, and fail-closed negative controls (`user_consented=false`, `Actor::Ai`, `untrusted_external`, `relay_url` override) verified zero-mock in `crates/flx-daemon/tests/wave33_link_core_and_feedback_vectors.rs`.
- **Tightened Ratchet & Live E2E Parity**:
  - Restores `scripts/perf-ratchet.sh` and `clients/macos/scripts/build-and-verify-macos.sh` to `<= 4.55 MiB` (`4,771,020` B) post-Wave 32 slimming and updates `scripts/e2e-live-stack.sh` MCP tool assertion to `21` tools.

## 22. Wave 39 Unified Multi-Format Subscription Importer & Adaptive Anti-Censorship `ProtocolLadder`

- **5-Format Auto-Detecting Subscription Importer (`crates/flx-core/src/subscription/{mod,guard,singbox,singbox_rules,sip008}.rs`, `crates/flx-daemon/src/sub_parse_body.rs`)**:
  - Losslessly auto-detects and imports Sing-box JSON (`vless`, `vmess`, `trojan`, `shadowsocks`/`ss2022`, `hysteria2`, `tuic`, `wireguard`, `anytls` + `selector`/`urltest` groups + `route.rules`/`route.final`), Shadowrocket/Surge `.conf` INI (`[Proxy]`, `[Proxy Group]`, `[Rule]`, including `anytls`), SIP008 JSON (`servers` + `bytes_used`/`bytes_remaining`), Clash/Mihomo YAML, and Base64/plaintext multi-line share URIs (with UTF-8 BOM tolerance and bounded Base64 structured unwrapping).
  - Enforces fail-closed 1 MiB payload / 2048 node / 4096 rule caps, rejects NUL/control characters and non-global SSRF hosts via `flx-core/src/host.rs` (`is_non_global_ipv6`, `extract_canonical_host`), strips reserved transport override keys, redacts secrets on serialization, and extracts provider info pseudo-nodes (`Traffic Reset:`, `剩余流量`, `过期时间`, etc.) into structured `SubscriptionInfoMetadata`.
- **Adaptive Anti-Censorship `ProtocolLadder` & `route.ladder_status` (`crates/flx-core/src/routing/protocol_ladder*.rs`, `crates/flx-daemon/src/handlers_wave39_ladder.rs`, `flxctl route ladder-status`)**:
  - Automatically demotes across ordered protocol echelons (`QuicHighThroughput` [Hysteria2/TUIC/MASQUE] -> `StealthTcpUtls` [VLESS-Reality/AnyTLS] -> `CovertTunnel` [Trojan/WS/gRPC/Shadowsocks/VMess] -> `Fallback`) upon real failure signals (`QuicBlocked`, `DpiReset`, `TlsHandshakeTimeout`, `ConsecutiveTimeout`), with anti-flap hysteresis (`demote_threshold`, `min_dwell_time`), exponential backoff cooldowns, single-flight probe-gated recovery back to optimal protocols, and fail-closed enforcement of `OutagePolicy::StrictHold` pool boundaries (zero pool escape).
  - Exposed read-only via `route.ladder_status` JSON-RPC 2.0 (enforcing trusted read guard, `JsonObj::deny_unknown`, and strict `trim` slug checks) and `flxctl route ladder-status [--group <id>] [--scope <scope>]`.

## 23. Fake-IP-Safe Real Handshake Latency Prober (`probe_epoch`), Native macOS Cursor Rects & Reactive V1 i18n

- **Fake-IP-Aware Direct Egress & Real Protocol Handshake Probing (`flx-core/src/diagnose/prober.rs`, `flx-proto/src/transport/egress.rs`, `flx-proto/src/probe*.rs`, `flx-daemon/src/{latency,runtime,handlers_wave6,handlers_wave10}.rs`)**:
  - Classifies public external hostnames whose system DNS resolves solely to `198.18.0.0/15` as `ResolvedProbeTarget::FakeIpTransparent` instead of falsely rejecting them with `ssrf_dns_resolved_non_global`, while keeping literal Fake-IPs (`198.18.0.1`), loopback, RFC1918, link-local, metadata (`169.254.169.254`), and internal/local hostnames (`*.local`, `*.internal`) strictly blocked.
  - When a host Fake-IP TUN is active, `detect_physical_egress_v4()` binds direct UDP `:53` and pure-Rust RFC 8484 DoH (`223.5.5.5` / `1.1.1.1`) bootstrap resolution and direct probe sockets to the physical NIC IPv4 (100% safe Rust, zero `unsafe`, zero new crates), bypassing TUN DNS hijack and 2ms fake local SYN-ACK responses.
  - Measures genuine end-to-end TLS (`tokio-rustls`) / QUIC (`quinn`) handshake latency for `AnyTLS`, `Trojan`, `NaiveProxy`, TLS/REALITY-enabled `VLESS`/`VMess`/`Shadowsocks`, `Hysteria2`, and `TUIC` (falling back to transparent Fake-IP when firewalled), persists measured RTTs immediately to `nodes.list`, and increments monotonic `probe_epoch` surfaced on `status` and `nodes.test_latency` for instant macOS UI sync.
- **macOS V1 UX Polish (`clients/macos/Sources/{FlxClientCore/V1Copy*.swift,FlxMacApp/FlxCursorModifier.swift}`)**:
  - Adds AppKit-backed `resetCursorRects()` + `hitTest(_:) -> nil` `.flxCursor(.pointingHand)` across all interactive controls (respecting `@Environment(\.isEnabled)`) and `.resizeLeftRight` on resizable split dividers without corrupting the `NSCursor` stack.
  - Packs all 439 V1 multi-language UI entries into zero-codegen static UTF-8 tables (`V1Copy`), enabling instant zero-Chinese-leakage locale switching across Home, Proxy Nodes/Rules, Mesh, Settings (6 tabs + `⌘K`), Feedback, and Menubar while keeping the all-in-one `flx.app` bundle under `6.000 MiB`.

## 24. Zero-VPS 4-Tier Mesh Transport Ladder & Cross-Subnet ICMP Reachability

- **Zero-VPS 4-Tier Transport Stack (`flx-mesh/src/zero_vps/*`)**:
  - **Tier 1 (LAN Direct UDP)** → **Tier 2 (Global IPv6 `2000::/3` Direct UDP)** → **Tier 3 (RFC 5389 Public STUN + Simultaneous AEAD UDP Hole-Punching)** → **Tier 4 (Zero-VPS Serverless E2E-Encrypted Public Fallback Relay)**.
  - Binds the mesh UDPv4 socket to the physical non-TUN egress IPv4 (`discover_physical_ipv4`, bypassing Clash Fake-IP `198.18.0.0/15` and CGNAT `100.64.0.0/10`) so public STUN discovers the real WAN NAT mapping.
  - Replaces unreachable placeholder `tls://relay-*.flx.network:443` defaults with a zero-account, zero-VPS multi-provider serverless pool (`mqtts://broker.emqx.io:8883`, `wss://broker.emqx.io:8084/mqtt`, `https://ntfy.sh:443`, `mqtts://test.mosquitto.org:8883`, `mqtts://broker.hivemq.com:8883`) while preserving explicit user-configured custom `flx-relay` (`tls://...`) URLs.
  - Enforces strict zero-metadata E2E privacy: BLAKE3-hashed opaque topics (`flx/v1/<hex24>/rv`, `<circle>/p/<hex16>`), QoS 0 `retain=false`, and ChaCha20-Poly1305 AEAD encryption on every rendezvous announcement and L3 IPv4/ICMP frame, with automatic `<= 1.5s` relay failover and background UDP hole-punch auto-upgrade.
- **Control Plane, CLI, FFI & Android VPN Wiring (`flx-daemon`, `flx-cli`, `flx-ffi`, `FlxVpnService.java`)**:
  - Exposes `mesh.transport_status`, `mesh.ping`, `mesh.zero_vps_start`, and `mesh.zero_vps_stop` JSON-RPC 2.0 endpoints and CLI subcommands (`flxctl mesh ping <peer> [-c N]`, `flxctl mesh transport-status`, `flxctl mesh zero-vps-peer`) plus `flx-ffi` TUN L3 ICMP forwarding with Android `VpnService.protect(fd)` socket loop protection.
