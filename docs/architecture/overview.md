# flx Architecture Overview (Wave 4: Full-Stack Single Core, C-ABI FFI, Enterprise/Mesh & Sandbox)

`flx` is an Apache-2.0, clean-room Rust single-core VPN & programmable network control plane designed for both **humans** and **AI agents**.

## 1. Layered Workspace Architecture (Strict 7-Crate One-Way DAG)

```
┌──────────────────────────────────┐ ┌──────────────────────────────────┐
│  flx-cli (`flxctl` + `mcp`)      │ │  flx-ffi (C11/C++ ABI staticlib  │
│                                  │ │   & cdylib -> `flx_core.h`)      │
└────────────────┬─────────────────┘ └─────────────────┬────────────────┘
                 └──────────────────┬──────────────────┘
                                    ▼
┌────────────────────────────────────────────────────────────────────┐
│  flx-daemon (0600 UDS JSON-RPC 2.0 + Capability Token + Runtime)  │
└──────────────────┬─────────────────────────┬───────────────────────┘
                   ▼                         ▼
┌─────────────────────────────────┐ ┌────────────────────────────────┐
│  flx-capture (Mixed Inbound,    │ │  flx-proto (P0 + P1/P2 VPN,    │
│   Selective Invalidation,       │ │   Orthogonal P2P Mesh,         │
│   SysProxy Guard, TUN + L3      ├─►   Encrypted DNS, Compact       │
│   Fast-Path, KillSwitch, Scene) │ │   .flxgeo, EWMA Failover)      │
└──────────────────┬──────────────┘ └───────────────┬────────────────┘
                   └───────────────┬────────────────┘
                                   ▼
┌────────────────────────────────────────────────────────────────────┐
│  flx-core (Config/6 Themes, Trie Routing, Fake-IP/Sniffing,       │
│            Bounded-Fuel Script Sandbox, Five-Plane QoS/Trust &     │
│            Taint Guard, 4 AI Guardrails, Isolated Proxy)           │
└───────────────────────────────┬────────────────────────────────────┘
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
- `flx-capture`: `["flx-core", "flx-proto", "flx-i18n"]`
- `flx-daemon`: `["flx-core", "flx-proto", "flx-capture", "flx-i18n"]`
- `flx-cli`: `["flx-daemon", "flx-core", "flx-proto", "flx-capture", "flx-i18n"]`
- `flx-ffi`: `["flx-daemon", "flx-core", "flx-proto", "flx-capture", "flx-i18n"]` (no reverse dependencies allowed)

## 2. `flx-proto`: Clean-Room P0 Protocol & Transport Pipeline

- **Orthogonal Transports (`transport/`)**: Composable `Transport` stack supporting TCP, TLS (`tokio-rustls` + `ring`, SNI/ALPN/Reality parameter model), RFC 6455 WebSocket, HTTPUpgrade, XHTTP split-stream framing, and `OutboundTransport` for arbitrary multi-hop chaining.
- **Stream & Proxy Protocols**:
  - **Shadowsocks AEAD** (`aes-128-gcm`, `aes-256-gcm`, `chacha20-poly1305`) & **SS2022** (`2022-blake3-aes-128-gcm`, `2022-blake3-aes-256-gcm` with `blake3` session subkey derivation, `±30s` timestamp drift guard, and salt replay cache).
  - **Trojan over TLS** (`SHA-224(password)` hex + CRLF + SOCKS5 address framing over `tokio-rustls`).
  - **VLESS v0 + XTLS-Vision** (UUID + Addons + TCP/UDP/Mux + response header stripping + Vision padding frames, composable over TCP/TLS/WebSocket/HTTPUpgrade/XHTTP).
  - **QUIC Family via `quinn`**: **Hysteria2** (Brutal CC bandwidth negotiation, HTTP/3 `/auth`, `0x401` TCP streams, fragmented QUIC Datagram UDP reassembly) and **TUIC v5** (`Authenticate`, `Connect`, native QUIC Datagram `Packet`).
  - **WireGuard + AmneziaWG** (`boringtun::noise::Tunn` Noise_IKpsk2 L3 encryption + AmneziaWG `Jc`/`Jmin`/`Jmax` junk init packets, `S1`/`S2` handshake padding, and `H1`–`H4` magic header rewriting).
  - **VMess AEAD**, **AnyTLS** (dynamic length padding), **MASQUE** (RFC 9298 `CONNECT-UDP` / RFC 9484 `CONNECT-IP` Capsules & Datagrams), and **Multi-Hop `ChainOutbound`**.
  - **P1/P2 Enterprise Protocols (`enterprise.rs`, `enterprise_vpn.rs`, `enterprise_desc.rs`)**: OpenVPN (`.ovpn` lossless importer + UDP/TCP `P_CONTROL_HARD_RESET_CLIENT_V2` / `P_DATA_V2`), OpenConnect / AnyConnect (CSTP `STF\x01` + DTD-safe XML auth), IKEv2 (RFC 7296 28-byte header + payload chain), plus strongly-typed descriptors & URI parsers for SSH `direct-tcpip`, Snell, NaiveProxy, Mieru, and TrustTunnel.
  - **Orthogonal P2P Mesh (`mesh.rs`)**: Independent Tailscale/Headscale & EasyTier/ZeroTier overlay with MagicDNS suffix matching (`*.ts.net` / custom tailnet), CGNAT (`100.64.0.0/10`) peer routing, and DERP relay fallback — never conflicting with exit VPN routes.
- **EWMA Quality Prober & Auto-Failover (`ewma.rs`)**: Real TTFB + jitter + loss sliding score with hysteresis ratio and dwell cooldown to prevent flapping while failing over immediately on consecutive failures.
- **Encrypted DNS (`dns_client.rs`, `dns_wire.rs`) & Compact `.flxgeo` (`geo.rs`)**: Do53 (UDP/TCP), DoH, DoT, and DoQ (`quinn`), plus a `< 200 KB` compiled binary GeoIP/domain rule bundle with `O(log N)` CIDR lookup and `O(labels)` suffix trie lookup.

## 3. `flx-capture`: Traffic Capture & Cross-Platform System Integration

- **Single-Port Mixed Inbound (`mixed.rs`)**: Sniffs the first byte on `127.0.0.1:<port>` to serve HTTP `CONNECT`, plain HTTP proxy, and SOCKS5 simultaneously, integrated with `FakeIpPool`, `Sniffer`, `RoutingEngine`, and `KillSwitch`.
- **Active Connection Tracker & Selective Connection Invalidation (`tracker.rs`)**: Tracks every active stream with its `RouteQuery`, `selected_outbound`, and cancel trigger. Mode/node/rule changes and 2PC rollbacks disconnect **only** streams whose resolved outbound changed, preserving unaffected long-lived streams.
- **System Proxy Atomic Snapshot & Proxy Guard (`sysproxy.rs`)**: Captures pre-existing OS settings before applying proxy changes idempotently, detects and self-heals external tampering, and restores the exact original snapshot on exit.
- **TUN, Linux `nftables` TProxy & L3 Zero-Unpack Fast-Path (`tun.rs`)**: Cross-platform `TunDevice` abstraction (`utun`, `/dev/net/tun`, `Wintun`), Linux `nftables` TProxy ruleset generator, and an `L3FastPathRouter` forwarding WireGuard/MASQUE traffic without userspace TCP/IP unpacking.
- **Fail-Closed Kill Switch (`killswitch.rs`) & Scene Auto-Switcher (`scene.rs`)**: Blocks non-pinned traffic when tunnel health drops while always exempting Anti-Self-Lockout pinned loopback/control-plane/LLM API endpoints; automatically switches `Rule`/`Global`/`Direct` policies by Wi-Fi SSID and network interface.

## 4. Local Security Control Plane (`flx-daemon`) & Human/AI Interface (`flx-cli`)

- `flx-daemon` exposes JSON-RPC 2.0 over a `0600` Unix Domain Socket protected by capability token auth, optionally hosts the live Mixed inbound with automatic selective invalidation on `state_version` changes (including Dead-Man's Switch auto-rollback), and provides `protocols.list`, `ewma.status`/`ewma.probe`, `inbound.status`, `killswitch.status`/`killswitch.set`, and `scene.status`/`scene.evaluate` RPCs.
- `flxctl` preserves fast synchronous offline cold-start (`--version`, `status --offline`, `protocols --offline`) with two-layer `ResponseEnvelope` output and built-in 9-tool stdio MCP server (`flxctl mcp`).
