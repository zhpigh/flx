# ADR 0005: Backward Compatibility, Universal Zero-Account Mesh, One-Click Self-Heal & 100-Year Connectivity Abstractions

- **Status**: Accepted (Wave 5)
- **License**: Apache-2.0
- **Date**: 2026-12-14

## Context

`flx` must simultaneously satisfy two opposite time horizons:

1. **100% Backward Compatibility with Existing VPN / Proxy / P2P Ecosystems**: Users migrating from Clash Verge, Shadowrocket, Surge, Sing-box, WireGuard `wg-quick`, Tailscale, EasyTier, ZeroTier, and legacy enterprise VPNs (`L2TP/IPsec`, `PPTP`, `SoftEther`) must be able to import configurations without friction, while never silently treating cryptographically broken legacy protocols as modern secure tunnels.
2. **Universal Resilient Connectivity Today & Over the Next 100 Years**: Real-world networks suffer from NAT double-boxing, ISP UDP QoS throttling, DPI first-packet resets, DNS poisoning, Captive Portals, PMTU blackholes, and corporate HTTP proxies. Simultaneously, core abstractions must not lock the kernel into pre-quantum key exchange (`X25519`-only) or terrestrial IPv4/TCP assumptions.

## Decisions

### 1. Lossless Multi-Ecosystem Config Importers & Explicit Weak-Crypto Warnings (`flx-core::config`)
- Added lossless parsers for **Shadowrocket / Surge `.conf`** (`[General]`, `[Proxy]`, `[Proxy Group]`, `[Rule]`), **WireGuard `wg-quick .conf`** (`[Interface]`, multiple `[Peer]` entries with exit vs mesh mounting metadata), and **Legacy VPN descriptors** (`L2TP/IPsec`, `PPTP`, `SoftEther`).
- All importers enforce a strict 1 MiB input cap (`L-007`), Unicode-safe scanning (`L-009`), and strip plaintext secrets into `credential_ref`.
- Any imported `L2TP/IPsec`, `PPTP`, or `SoftEther` node emits a structured `LegacyWeakCryptoWarning` inside the dual-layer envelope's `facts.legacy_warnings` and `diagnostic`, advising migration to `WireGuard`, `VLESS`, or `Hysteria2`.

### 2. Zero-Config Universal P2P Mesh (`crates/flx-mesh`, 9-Crate Strict One-Way DAG)
- **Sovereign Identity (`PeerIdentity`)**: Self-certifying Ed25519 identity (`flx://peer/<pubkey_hex>`) with deterministic zero-account `100.64.0.0/10` CGNAT derivation via BLAKE3, requiring zero cloud accounts while remaining interoperable with Tailscale, Headscale, ZeroTier, EasyTier, NetBird, and Nebula descriptors.
- **IPv6-First NAT Traversal & 443 Encrypted Relay**: Real RFC 5389 STUN Binding codec/probe, UPnP/NAT-PMP/PCP descriptors, RFC 8445 ICE candidate ranking (`IPv6 Direct > LAN Direct > STUN Hole-Punch > 443 Relay`), Disco real-time probes, and ChaCha20-Poly1305 encrypted 443-style TCP relay with automatic downgrade/upgrade.
- **End-State Truth Invariant**: Links start in `PendingVerify` and only report `DirectVerified` or `RelayedVerified` after verified real probe receipts.
- **Cross-Plane Ecosystem Primitives**:
  - `UdpQosMonitor` + `LinkSwitchDebouncer` (`emo`): switches to TCP/443 relay under ISP UDP throttling and suppresses transient Wi-Fi RSSI flickers so healthy SSE/WebSocket streams are never dropped.
  - `PortExposureAcl` + Ed25519 challenge-response `InboundPeerContext` (`mgo`): default-deny port exposure blocking high-risk control ports (e.g., `:17320`) by default while passing verified `(peer_node_id, peer_pubkey_fingerprint)` to local apps on whitelisted ports (e.g., `:17322`).
  - `QosPacketScheduler` (`mgo` + `sen` + `ori` + `emo`): strict preemptive `ControlTunnel`, bounded drop-oldest `RealtimeAv`/`SpatialSensor` ring buffer, and isolated `ObjectStream`/`Bulk` queues preventing Head-of-Line blocking.
  - `PeerDrop`: end-to-end ChaCha20-Poly1305 chunked file transfer with per-chunk + whole-file SHA-256 verification and rate-limit backpressure.
  - `SubnetRouterTable`, `ExitNodeConfig`, `ServeFunnelRule`, and loopback-only `MobileCompanionConfig` requiring only `INTERNET` permission.

### 3. One-Click Self-Healing Engine (`crates/flx-heal`)
- **Ordered Protocol Escalation Ladder**: `Direct (IPv6/IPv4)` -> `UDP/QUIC` -> `TCP+TLS` (including ClientHello fragmentation) -> `443 WSS/H3/Proxy-over-Proxy/Decentralized Relay`.
- **Root-Cause Self-Heal Components**: Captive Portal HTTP 302 detection entering isolated `CaptivePortalAuth` without disarming `KillSwitch`, Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 racer, automatic PMTU blackhole clamping (`1420 -> 1280`), corporate HTTP CONNECT proxy chaining, and DNS poison detection with clean resolver failover.
- Every candidate must pass real bidirectional echo + throughput floor verification before reporting `HealState::HealthyVerified`.

### 4. 100-Year Forward-Looking Abstractions (`flx-core::future`)
- `KeyExchangeSuite` & `KeyExchangeNegotiator`: First-class `X25519` and post-quantum hybrid `HybridX25519MlKem768` negotiation descriptors to defend against harvest-now-decrypt-later attacks.
- `IntentRoute` & `plan_intent_route`: Goal-driven AI connectivity requests (`target`, `capability`, `preferred_region`, `qos_class`, `max_latency_ms`, `ttl_secs`, `preferred_medium`, `preferred_kex`, `plane_context`) mapped safely onto Anti-Self-Lockout-protected, TTL-bounded, human-preemptible isolated local proxies or ephemeral leases.
- `TransportMedium` & `MediumTransport`: Medium-agnostic bearer abstraction (`IpInternet`, `QuicDatagram`, `HttpsRelay`, `LocalNearFieldMesh`, `DelayTolerantDtn`) keeping core routing decoupled from terrestrial IP assumptions.

## Consequences

- Workspace expands cleanly from 7 to **9 crates** in a strictly enforced one-way DAG (`scripts/check-architecture.sh`), adding zero new third-party dependencies (`0 GPL`, Apache-2.0 clean-room preserved).
- Daemon RPC, `flxctl`, and `flxctl mcp` (now 14 tools) expose `heal.run`, `mesh.status`, `mesh.peers`, `mesh.expose`, and `intent.connect`, all enforcing fail-closed `parse_plane_context`, `UntrustedExternal` taint guards, `PortExposureAcl`, and authoritative `ControlPlane` audit versioning.
