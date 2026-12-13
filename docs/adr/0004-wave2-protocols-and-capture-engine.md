# ADR 0004: Wave 2 Clean-Room P0 Protocol Stack & Selective-Invalidation Capture Engine

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

Wave 2 upgrades `flx` from its Stage 1 control-plane skeleton into a production-capable, clean-room Apache-2.0 data plane covering modern censorship-resistant protocols, encrypted DNS, compact GeoIP, EWMA failover, and cross-platform traffic capture—while preserving strict engineering redlines:
- Zero `GPL`/`AGPL`/`LGPL`/`SSPL` transitive dependencies (every crate in `Cargo.lock` must pass SPDX allowlist verification).
- Single release binary `flxctl` strictly `< 12 MB`, cold-start `< 100 ms`, idle daemon RSS `< 25 MB`.
- `unsafe_code = "forbid"`, every non-generated `.rs` file `<= 400` lines, and strict 6-crate one-way DAG.

## Decisions

1. **6-Crate One-Way Dependency DAG**:
   - Introduce `flx-proto` (depends only on `flx-core`, `flx-i18n`) and `flx-capture` (depends on `flx-core`, `flx-proto`, `flx-i18n`).
   - Enforce the complete 6-crate graph and 400-line file cap via `scripts/check-architecture.sh` (with negative-control `--selftest`).

2. **Permissive, Size-Optimal Cryptography & QUIC Stack**:
   - Standardize TLS (`tokio-rustls` + `rustls`), QUIC (`quinn`), and AEAD/HKDF/HMAC on `ring` (`Apache-2.0 AND ISC`), avoiding `aws-lc-sys` CMake build overhead and binary bloat while maintaining 100% SPDX allowlist compliance.
   - Use `blake3` (SS2022), `boringtun` (`BSD-3-Clause`, Noise_IKpsk2 WireGuard), `sha2` (Trojan SHA-224), `md-5` & `aes` (legacy Shadowsocks / VMess AEAD) with `default-features = false` wherever possible.

3. **Orthogonal Transport Composition & Multi-Hop Chaining**:
   - Implement `TlsTransport`, `WebSocketTransport`, `HttpUpgradeTransport`, `XhttpTransport`, and `OutboundTransport` on the shared `flx_core::Transport` trait so any protocol (`VLESS`, `Trojan`, `SS2022`, `Shadowsocks`) composes orthogonally over any transport or upstream `Outbound` hop (`ChainOutbound`).

4. **Compact Compiled `.flxgeo` Binary Format**:
   - Replace 37 MB MMDB/geosite bloat with a compact binary `.flxgeo` bundle (`< 200 KB`) using sorted IPv4/IPv6 CIDR intervals (`O(log N)` binary search) and a reverse-label domain suffix trie (`O(labels)` lookup).

5. **Selective Connection Invalidation Wired to `state_version`**:
   - `ControlPlane` broadcasts every monotonic `state_version` mutation over a `tokio::sync::watch` channel (including asynchronous 2PC Dead-Man's Switch rollbacks).
   - `flx-capture`'s `ConnectionTracker` cancels **only** active connections whose resolved outbound changed, leaving unaffected long-lived streams untouched.

## Consequences

- Every P0 protocol, encrypted DNS mode (Do53/DoT/DoH/DoQ), multi-hop chain, and selective connection invalidation path is verified by real local loopback E2E tests with zero mocked sockets or fake timers.
- `flxctl` remains well under the 12 MB release binary size and 25 MB daemon RSS redlines while keeping offline CLI startup synchronous and sub-20 ms.
