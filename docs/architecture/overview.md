# flx Architecture Overview (Wave 5: Universal Zero-Account Mesh, One-Click Self-Heal & 100-Year Connectivity)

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
- **NAT Traversal, 443 Encrypted Relay & Debounced Roaming**: RFC 5389 STUN Binding codec/probe, UPnP/NAT-PMP/PCP descriptors, RFC 8445 IPv6-first ICE ranking, Disco probes, ChaCha20-Poly1305 encrypted 443 relay with seamless direct↔relay downgrade/upgrade, `UdpQosMonitor` anti-throttling switch, and `LinkSwitchDebouncer` preventing false SSE/WS drops during transient Wi-Fi RSSI flickers.
- **Remote Interconnect Primitives & Anti-HoL QoS**: `SubnetRouterTable`, `ExitNodeConfig`, `ServeFunnelRule`, default-deny `PortExposureAcl` (blocking high-risk `:17320` by default) with Ed25519-verified `(peer_node_id, peer_pubkey_fingerprint)` passthrough (`:17322`), `PeerDrop` encrypted chunked file transfer with SHA-256 & backpressure, `QosPacketScheduler` (preemptive `ControlTunnel` + bounded drop-oldest `RealtimeAv`), and loopback-only `MobileCompanionConfig`.

## 4. `flx-heal`: One-Click Self-Healing Connectivity Engine

- **Protocol Escalation Ladder**: `Direct (IPv6/IPv4)` → `UDP/QUIC` → `TCP+TLS` (including ClientHello fragmentation) → `443 WSS / H3 / Proxy-over-Proxy / Decentralized Relay`, requiring real bidirectional data proof before reporting `HealthyVerified`.
- **Root-Cause Self-Healing**: Captive Portal HTTP 302 detection entering isolated `CaptivePortalAuth` while keeping `KillSwitch` armed, Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 racing, automatic PMTU blackhole clamping (`1420 -> 1280`), corporate HTTP CONNECT proxy chaining, and DNS poison detection with clean resolver failover.

## 5. Control Plane (`flx-daemon`), CLI (`flxctl`), 14-Tool MCP & `flx-ffi`

- Exposes `heal.run`, `mesh.status`, `mesh.peers`, `mesh.expose`, and `intent.connect` alongside Wave 1–4 RPCs over the `0600` UDS JSON-RPC 2.0 server, CLI subcommands (`flxctl heal`, `flxctl mesh`, `flxctl intent`), and 14 native stdio MCP tools (`flxctl mcp`), all enforcing fail-closed `parse_plane_context`, `UntrustedExternal` taint isolation, and authoritative `ControlPlane` audit versioning.
