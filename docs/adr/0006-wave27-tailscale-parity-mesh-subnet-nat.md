# ADR 0006: Wave 27 Tailscale-Parity Mesh Core (CGNAT IPAM, MagicDNS, Subnet Router, Symmetric NAT & DERP Relay)

- **Status**: Accepted (Wave 27-Core)
- **Scope**: `crates/flx-mesh/` (zero external crate additions, Apache-2.0, `unsafe_code = "forbid"`)

## Context

To achieve 100% zero-config Tailscale parity with sovereign zero-account ownership inside `flx-mesh`, peers need:
1. Stable deterministic `100.64.0.0/10` virtual LAN IPs derived from permanent public key fingerprints with collision probing and explicit overrides.
2. Instant `<device-slug>.flx` forward and `in-addr.arpa` reverse MagicDNS resolution with strict injection rejection and immediate invalidation on disconnect/forget.
3. Fail-closed Subnet Router advertisement and explicit human approval with routing-loop prevention and Longest-Prefix Match (LPM).
4. Dual-Symmetric NAT traversal combining concurrent multi-STUN NAT classification, Birthday-Paradox UDP port-prediction punching, UPnP/NAT-PMP/PCP port-mapping codecs, Trust-Circle Peer-Assisted Auto-Relay, and an ultra-light stateless DERP-equivalent relay engine (`MeshRelayServer`).

## Architecture Decisions

### 1. Deterministic CGNAT IPAM (`crates/flx-mesh/src/ipam.rs`)
- Uses domain-separated BLAKE3 (`flx-mesh-ipam-v2:`) over `(network_scope, pubkey_fingerprint, attempt)` to derive stable host IPv4 addresses inside `100.64.0.0/10`.
- Structurally excludes `.0`, `.255`, `100.64.0.0/24`, `100.127.255.0/24`, and the reserved MagicDNS VIP `100.100.100.100`.
- Supports collision detection, deterministic probing up to `MAX_IPAM_PROBE_ATTEMPTS`, permanent fingerprint pinning across reconnects, and explicit human overrides.

### 2. Embedded MagicDNS (`crates/flx-mesh/src/magic_dns.rs`, `magic_dns_wire.rs`)
- Normalizes device names into RFC 1035 single-label slugs (`<device-slug>.flx`) while rejecting dots, path traversal (`..`, `/`, `\`), control/bidi characters, metacharacters, and reserved names.
- Synchronizes with `SovereignPairManager` lifecycle inside `MeshEngine`: `Disconnected` and `forget` immediately stop both forward (`A` / route query) and reverse (`PTR`) resolution; `Reconnect` restores the pinned IP immediately.
- Includes an RFC 1035 UDP DNS wire responder (`answer_dns_packet`) returning `NOERROR` for active peers and `NXDOMAIN` for unknown/disconnected/forgotten peers.

### 3. Fail-Closed Subnet Router (`crates/flx-mesh/src/subnet_router.rs`)
- Every advertised CIDR starts in `SubnetApprovalState::PendingApproval` and is invisible to `lookup()` until explicitly approved.
- Enforces anti-loop invariants: rejects default routes (`0.0.0.0/0`, `::/0`, which require Exit Node), self-gateway announcements, CIDRs containing the gateway VIP, overlaps with `100.64.0.0/10` / loopback / link-local / multicast, overlaps with local host LAN subnets, and split-horizon hairpin forwarding loops.
- Resolves destinations strictly by Longest-Prefix Match (highest `prefix_len`), breaking ties by lowest `metric`.

### 4. Dual-Symmetric NAT Traversal & Port Mapping (`nat_traversal.rs`, `nat_birthday.rs`, `port_mapping.rs`)
- `probe_stun_concurrent` and `probe_stun_with_filtering` send parallel RFC 5389/5780 STUN Binding and `CHANGE-REQUEST` probes to classify `OpenInternet`, `FullCone`, `RestrictedCone`, `PortRestrictedCone`, `Symmetric` (with sequential vs random port stride inference), and `UdpBlocked`.
- `birthday_paradox_udp_punch` predicts sequential NAT strides and sprays `DiscoFrame::Ping`/`Pong` across bounded local UDP sockets with deterministic task cleanup.
- `port_mapping.rs` adds RFC 6887 PCP `MAP` request/response codecs + UDP probe, injection-safe UPnP IGD SOAP/SSDP codecs, and PCP -> NAT-PMP cascade (`probe_best_port_mapping`).

### 5. Peer-Assisted Auto-Relay & Stateless DERP Engine (`peer_relay.rs`, `derp_state.rs`, `derp_relay.rs`, `derp_client.rs`)
- `select_peer_relay_helper` ranks trusted, connected, opt-in trust-circle nodes (`OpenInternet > FullCone > RestrictedCone`, then lowest RTT).
- `PeerAssistedRelayNode` forwards `PeerRelayEnvelope` UDP frames opaquely using ChaCha20-Poly1305 end-to-end encryption between peers; the helper holds zero decryption keys and enforces trusted-tag ACLs plus per-peer rate quotas.
- `MeshRelayServer` + `DerpRelayClient` provide a zero-dependency TCP DERP-equivalent relay with per-IP connection quotas, global peer caps, per-peer packet/byte rate limits (`QuotaExceeded`), idle peer reaping, zero-plaintext ciphertext forwarding, and deadlock-free `watch::Receiver<bool>` graceful shutdown.
