# flx

> **Apache-2.0 clean-room Rust VPN & programmable network control plane built for both humans and AI agents.**
>
> **面向未来的、人与 AI 共治的 Apache-2.0 纯 Rust 单内核网络与代理控制平面。**

[English](#why-flx) | [中文说明](#中文简介) | [Architecture](docs/architecture/overview.md) | [ADRs](docs/adr/) | [AI Skill](skills/flx/SKILL.md)

---

## Why flx

Traditional VPN clients wrap copyleft cores in heavy desktop shells and assume only humans click buttons. `flx` is a clean-room **Apache-2.0** Rust single core (`unsafe_code = "forbid"` across all 8 core/data/mesh/heal/control/CLI crates, with a thin panic-safe `flx-ffi` C11 ABI library) featuring:

- **100% Backward-Compatible Config Importers, Real Subscriptions & Usability Backend (`flx-core::config`, `flx-daemon`, `flx-capture`)**: Lossless import of Share URIs, Base64 subscriptions (including real HTTP/HTTPS `sub.fetch` with SSRF/taint guard & redacted audit + node grouping & safe `nodes.remove`), Clash YAML, Sing-box JSON, **Shadowrocket & Surge `.conf`** (`[General]`, `[Proxy]`, `[Proxy Group]`, `[Rule]`), **WireGuard `wg-quick .conf`** (`[Interface]` + multiple `[Peer]`), concurrent TCP latency probing (`nodes.test_latency`, bounded Semaphore `<= 8`), Human-only atomic `0600`-snapshot macOS/OS system proxy toggle (`sysproxy.apply`), lock-free Mixed throughput & bounded 64-connection telemetry (`traffic.stats`, `connections.list`), and legacy enterprise VPN descriptors (`L2TP/IPsec`, `PPTP`, `SoftEther`) with explicit `LegacyWeakCryptoWarning` diagnostics recommending `WireGuard`/`VLESS`/`Hysteria2`.
- **Zero-Config Universal P2P & Liquid Mesh (`crates/flx-mesh`)**: Sovereign Ed25519 identity (`flx://peer/<pubkey_hex>`), zero-account deterministic CGNAT (`100.64.0.0/10`), **Liquid Mesh** bidirectional shortest/fastest cycle-free path engine (`MAX_LIQUID_HOPS = 3`) with per-destination optimal egress & QoS lane separation (`ControlTunnel`/`RealtimeAv` low-jitter vs `ObjectStream`/`Bulk` high-throughput), hysteresis damping, battery/metered down-weighting, `ShareEgressPolicy` sovereignty & 0ms Human preemption, RFC 5389 STUN + UPnP/NAT-PMP/PCP + IPv6-first RFC 8445 ICE + Disco + ChaCha20-Poly1305 443 encrypted relay, default-deny `PortExposureAcl`, `PeerDrop`, and anti-HoL multi-QoS scheduler.
- **One-Click Self-Healing Connectivity (`crates/flx-heal`)**: Automatic protocol escalation ladder (`Direct -> UDP/QUIC -> TCP+TLS/ClientHello Fragment -> 443 WSS/H3/Proxy-over-Proxy/Decentralized Relay`), Captive Portal HTTP 302 isolated auth (never disarms Kill Switch), Happy Eyeballs v2 (RFC 8305), automatic PMTU blackhole clamping (`1420 -> 1280`), corporate HTTP CONNECT chaining, and DNS poison failover — verified by real bidirectional end-state truth probes.
- **100-Year Forward Abstractions, Multi-Protocol Data Plane, Self-Evolving Routing & Unified Anti-Leak DNS (`flx-core::{dns,routing::adaptive}`, `flx-proto::{anytls,trojan,vless,ss_aead,ss2022,hysteria2}`, ADR 0005)**: Pluggable `OutboundDialer` + `DialerRegistry` with `CryptoSuiteId::X25519MlKem1024Hybrid`, `CarrierKind` (`RealtimeStream`/`NearFieldMesh`/`DelayTolerantBundle`), and `TransportPolymorph`; real zero-GPL AnyTLS v2, Hysteria2 (QUIC HTTP/3 `/auth` 233 + `0x401` TCP framing + `PinnedCertVerifier` + `BootstrapResolver`), Shadowsocks-2022 (`2022-blake3-aes-256-gcm` & `2022-blake3-chacha20-poly1305` with auto-routing from Clash/Shadowrocket `type: ss`), Trojan-over-TLS, VLESS-over-TLS/TCP, and Shadowsocks AEAD (`aes-256-gcm` / `chacha20-ietf-poly1305`) wired directly into `MixedInbound` with fail-closed `outbound_protocol` telemetry; single-kernel `UnifiedDnsEngine` (`*.flx.mesh` + `custom_records` zero-hijack, bounded 4,096-entry LRU `198.18.0.0/15` Fake-IP with `MixedInbound` reverse-lookup, `china_direct`/overseas split, `dns.resolve`/`dns.stats` RPCs); bounded `AdaptiveNodeScorer` (EMA RTT + `Closed`/`Open`/`HalfOpen` circuit breaker) with 3-hop in-region failover, sleep-wake `network.recover` pool/DNS flush RPC, strict anti-drift `auto:<REGION>` policy groups, 8 built-in zero-regex Service Packs, `AppProcess` matching, RSI #09 `0600` anti-TOCTOU `.bak` dual-generation persistence for `profile.json`/`rules.json`, and `rules.{list,set,test}` RPCs.

- **Kernel-Level AI Safety Guardrails + Five-Plane Taint Isolation (`ori · emo · flx · mgo · sen`)**: Anti-Self-Lockout Pin, 2PC + Dead-Man's Switch auto-rollback, Ephemeral TTL Overlay, Human Preemption + redacted monotonic Audit Ledger, AI Isolated Local Proxy (`127.0.0.1:0`), isomorphic `client_plane` / `qos_class` / `trust` metadata, and hard `UntrustedExternal` taint isolation (blocks permanent config edits, Kill Switch disarm, or Human preemption; caps ephemeral TTL `<= 300s`).
- **Full Clean-Room Protocol Stack (P0 + P1/P2 Enterprise + Orthogonal P2P Mesh)**:
  - **P0**: Direct, Reject, SOCKS5, HTTP CONNECT, Shadowsocks AEAD, Shadowsocks 2022 (`blake3` + replay guard), Trojan, VLESS + XTLS-Vision, Hysteria2 (Brutal CC + fragmented UDP), TUIC v5, WireGuard + AmneziaWG, VMess AEAD, AnyTLS, MASQUE (`CONNECT-UDP`/`CONNECT-IP`), and arbitrary Multi-Hop `ChainOutbound`.
  - **Transports & Encrypted DNS**: TCP, TLS (`tokio-rustls` + `ring`), Reality params, WebSocket, HTTPUpgrade, XHTTP, QUIC (`quinn`), CSTP, DERP, Do53 (UDP/TCP), DoT, DoH, DoQ, MagicDNS, compact `< 200 KB` `.flxgeo`, and EWMA hysteresis failover.
  - **P1/P2 Enterprise**: OpenVPN (lossless `.ovpn` importer + UDP/TCP `P_CONTROL_HARD_RESET_CLIENT_V2`/`P_DATA_V2`), OpenConnect / AnyConnect (CSTP `STF\x01` + DTD-safe XML auth), IKEv2 (RFC 7296), SSH Tunnel (`direct-tcpip`), Snell, NaiveProxy, Mieru, and TrustTunnel.
  - **Orthogonal Global P2P Mesh**: Independent Tailscale / Headscale & EasyTier / ZeroTier overlay with MagicDNS (`*.ts.net` / custom tailnet), CGNAT `100.64.0.0/10` peer routing, and DERP relay fallback — never conflicting with exit VPN routes.
- **Bounded-Fuel Sandbox Script Engine (`flx-core::script`)**: Pure-Rust zero-dep programmable rule/DNS/scene evaluator (`domain_suffix`, `cidr`, `qos`, `scene`, `plane`, `hour_in`, `if/else`, `return "proxy"|"direct"|"reject"|"node:<name>"`) with hard fuel, depth, size (`16 KiB`), and allocation (`64 KiB`) budgets, zero FS/net/env escape, and safe fallback isolation.
- **6 Authoritative Themes & 200-Locale Global i18n (26 Full Packs, 4 RTL)**: Persisted 6-tier `ThemePreference` (`system | light | dark | midnight | warm-paper | high-contrast`, never overwriting `system`), compact 200-locale BCP-47 manifest (`en` + `zh-Hans` embedded, 26 packs hot-loadable including `ar`/`fa`/`he`/`ur` RTL), and Dual-Layer machine/human `ResponseEnvelope`.
- **All-Platform Native Clients & Unified C-ABI (`packaging/ffi/flx_core.h` + `crates/flx-ffi`)**:
  - **4 Desktop**: macOS (SwiftUI + AppKit menu bar + `SMAppService`), Windows (Wintun service + WinUI/WebView2), Linux (hardened `systemd` + GTK4 panel), HarmonyOS PC.
  - **3 Mobile**: iOS (`NEPacketTunnelProvider` + `CFlxCore`), Android (`VpnService` + JNI + Compose), HarmonyOS NEXT (`VpnExtensionAbility` + N-API + ArkTS).
  - **TV, Router & 4 Browsers**: Apple TV (`tvOS` LAN-push), Android TV (D-Pad), OpenWrt (`nftables` TProxy) / Asuswrt-Merlin Entware / MikroTik RouterOS `FROM scratch` OCI + 800px lightweight WebUI, and Chromium / Firefox / Safari / Edge extension.

---

## Quick Start

```bash
# Seconds-level fast static & cross-platform RSI gate
just check-fast

# Full single completion gate (fmt, clippy, workspace tests, licenses, 9-crate DAG,
# 26-pack i18n, 200-locale sync, native platform shells, real C11 FFI link & run)
just check

# Release binary size, cold-start latency, and idle daemon RSS benchmark
just bench

# Full-stack live E2E verification against real release-cli flxctl & running daemon (11 chains, 0 mocks)
just e2e-live

# Check offline status, protocol capabilities, and read-only OS system proxy state
flxctl status --offline --json
flxctl protocols --offline --json
flxctl sysproxy status --offline --json

# Run zero-storage pure-ciphertext self-hosted Relay & one-time pairing URIs (`flx://pair?...`)
flxctl relay --listen 127.0.0.1:0 --resume-grace-secs 30 --json
flxctl pair create --relay https://relay.example.com --ttl-secs 300 --json
flxctl pair inspect "flx://pair?relay=..." --json

# Start the 0600 UDS daemon with capability token auth (optional loopback Mixed inbound)
flxctl daemon --socket /tmp/flx.sock --token-file /tmp/flx.token --mixed-listen 127.0.0.1:7890

# Import nodes, diagnose/self-heal a target, inspect Mesh, or spin up an intent/isolated proxy
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token import ./profile.conf --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token diagnose https://example.com --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token heal 127.0.0.1:443 --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token mesh status --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token liquid status --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token liquid route github.com --qos ControlTunnel --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token intent connect api.example.com:443 --qos realtime_av --ttl 120 --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token isolated-proxy create --outbound direct --ttl 60 --reason "probe" --json

# 6-tier theme & global BCP-47 locale preferences
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token theme warm-paper --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token locale zh-Hans --json
```

### Native MCP Server (`flxctl mcp`)

Add `flxctl` directly to any MCP-compatible AI agent harness:

```json
{
  "mcpServers": {
    "flx": {
      "command": "flxctl",
      "args": ["mcp"]
    }
  }
}
```

Exposes 16 typed tools (`flx_status`, `flx_list_nodes`, `flx_probe_target`, `flx_diagnose`, `flx_switch_mode`, `flx_select_node`, `flx_add_temp_rule`, `flx_create_isolated_proxy`, `flx_rollback`, `flx_heal`, `flx_mesh_status`, `flx_mesh_peers`, `flx_mesh_expose`, `flx_intent_connect`, `flx_liquid_status`, `flx_liquid_route`) with fail-closed five-plane `client_plane` / `qos_class` / `trust` parameters and cross-repo authoritative wire vectors in [`contracts/rpc-contract-vectors.json`](contracts/rpc-contract-vectors.json).

---

## Architecture (Strict 9-Crate One-Way DAG)

```mermaid
flowchart TD
    CLI["flx-cli (flxctl + 16-tool flxctl mcp)"] --> DAEMON["flx-daemon (0600 UDS JSON-RPC 2.0 + Capability Token)"]
    FFI["flx-ffi (C11/C++ staticlib/cdylib -> packaging/ffi/flx_core.h)"] --> DAEMON
    DAEMON --> HEAL["flx-heal (Escalation Ladder, Captive Portal, Happy Eyeballs v2, PMTU, Proxy Chain, DNS Heal)"]
    DAEMON --> CAPTURE["flx-capture (Mixed Inbound, Selective Invalidation, TUN/L3, SysProxy, KillSwitch, Scene)"]
    DAEMON --> MESH["flx-mesh (Ed25519 Sovereign ID, CGNAT, STUN/ICE/443 Relay, Anti-HoL QoS, PortACL, PeerDrop)"]
    HEAL --> CAPTURE
    HEAL --> MESH
    CAPTURE --> PROTO["flx-proto (P0 + P1/P2 Enterprise, Orthogonal Mesh Wire, DNS, .flxgeo, EWMA)"]
    MESH --> PROTO
    PROTO --> CORE["flx-core (URI/Clash/Sing-box/Surge/wg-quick/Legacy Importers, 6 Themes, Trie, Script Sandbox, Taint Guard, Future Traits)"]
    CORE --> I18N["flx-i18n (200-Locale BCP-47 Registry + Embedded en/zh-Hans + 26-Pack Hot-Loader)"]
```

See [docs/architecture/overview.md](docs/architecture/overview.md) and ADRs under `docs/adr/` (including [ADR 0004](docs/adr/0004-five-plane-hooks-ffi-and-sandbox.md) and [ADR 0005: Backward Compatibility, Universal Mesh, Self-Heal & 100-Year Connectivity](docs/adr/0005-backward-compat-and-future-connectivity.md)).

---

## Measured Wave 9 Final Metrics

Measured locally on macOS arm64 (`CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2`, Swift `-j 2`) across `scripts/bench-stage1.sh`, `clients/macos/scripts/build-and-verify-macos.sh`, `scripts/e2e-live-stack.sh`, `clients/router-webui/scripts/verify-router-webui.mjs`, `clients/browser-extension/scripts/verify-extension.mjs`, and `just check` (`[profile.release-cli]` inherits `release` with `panic = "abort"`, while `[profile.release]` enforces `panic = "unwind"` for `flx-ffi` `catch_unwind` safety):

| Metric | Target Redline | Measured (macOS arm64) |
|--------|---------------|------------------------|
| Single binary `flxctl` disk size (`release-cli`) | `<= 4.00 MB` (`<= 2.50 MB` goal) | **`2.23 MB`** (`2,339,824 bytes`) |
| `flxctl --version` cold start (10 runs median / P95) | `< 100 ms` | **`4.48 ms`** / **`5.84 ms`** |
| `flxctl status --offline --json` cold start (10 runs median / P95) | `< 100 ms` (`< 10 ms` median) | **`9.73 ms`** / **`18.96 ms`** |
| `flxctl daemon` idle RSS | `< 25.0 MB` (`< 5.0 MB` goal) | **`3.39 MB`** (`3,472 KB`) |
| All-in-one macOS `Flx.app` (`FlxMacApp` + signed `flxctl` + 26 locales) | `<= 5.00 MB` (`<= 4.00 MB` goal) | **`3.815 MB`** (`3,999,795 bytes`; 52.7x smaller than 201 MB) |
| `Flx.app` signed GUI cold start (`--bench-startup-json`, 5 runs median) | `< 500 ms` (inspector deferred) | **`82.59 ms`** init / **`93.43 ms`** process wall |
| `Flx.app` signed GUI idle memory (`--bench-startup-json`, 5 runs median) | `< 100 MB` RSS | **`27.03 MB`** RSS (`27,680 KB`) / **`9.16 MB`** `phys_footprint` |
| Router WebUI bundle (`clients/router-webui/public/`, zero-dep) | `< 300 KB` raw / `< 80 KB` gzip | **`152.04 KB`** raw / **`39.44 KB`** gzip (`7/7` + contract vectors) |
| Browser Extension (`clients/browser-extension/`) | `7/7` Chrome + contract vectors | **PASS** (`7/7`, 56 assertions, 0% idle diff) |
| macOS XCTest + Live Swift<->Rust UDS E2E & `<= 400`-line full Swift gate | `>= 32` tests, 0 over-limit | **PASS** (`33/33` XCTest, 50/50 `.swift` files `<= 400` lines) |
| `scripts/e2e-live-stack.sh` 11-chain live E2E (0 mocks) | Exit `0` | **PASS** (`11/11`) |
| `flx-ffi` Release C11 static link & execution harness (`panic = "unwind"`) | Exit `0` | **PASS** (`ABI 0x00010000`) |
| License & Supply-Chain Gate (`cargo deny` + `check-licenses.py`) | Apache-2.0 allowlist, 0 GPL | **PASS** (`170` permissive packages, `0` GPL/AGPL/LGPL/SSPL) |
| Zero-cost self-hosted Relay templates (`packaging/relay/`) | `FROM scratch` + 0-npm Worker | **PASS** (`< 5 MB` OCI + 190-line Worker) |

---

## 中文简介

`flx` 是一个从零构建、严格遵守 **Apache-2.0** 协议的纯 Rust 单内核代理与网络控制平面（零 GPL/AGPL/LGPL/SSPL 依赖、零第三方代理内核代码）。

- **全协议 + 零配置万能 Mesh + 一键自愈 + 100% 向后兼容**：覆盖 P0 现代协议、P1/P2 企业协议、无损导入 Shadowrocket/Surge/wg-quick 及遗留 VPN（显式 `LegacyWeakCryptoWarning` 告警）、去中心化 Ed25519 主权异地组网 `flx-mesh`（STUN/ICE/443 加密中继无缝升降级、防队头阻塞多 QoS、`PortExposureAcl` + 指纹透传、`PeerDrop` 加密直传）、一键断网自愈 `flx-heal`（自动协议升级阶梯、Captive Portal 隔离认证、Happy Eyeballs v2、PMTU 钳制、DNS 污染自愈），以及面向未来百年的 `KeyExchangeSuite` / `IntentRoute` / `TransportMedium` 抽象。
- **人机共治与五件套同构**：四大内核级 AI 安全护栏 + 五件套（`ori · emo · flx · mgo · sen`）`client_plane` / `qos_class` / `trust` 同构字段与 `UntrustedExternal` 污点护栏 + AI 隔离代理端口 + 原生 16 工具 MCP 服务器 + `contracts/rpc-contract-vectors.json` 跨仓权威契约向量。
- **全终端原生 + 6 档主题 + 200 语种全球化**：通过 `crates/flx-ffi` 真实 C11 ABI 静态/动态库统一驱动 4 桌面 / 3 手机 / 路由器 / 电视 / 4 浏览器扩展；内核同步 6 档权威主题（`system | light | dark | midnight | warm-paper | high-contrast`）与 200 语种注册表（26 份完整语言包含 4 个 RTL）。

## License

Licensed under the [Apache License, Version 2.0](LICENSE). All transitive dependencies are verified against the permissive allowlist in [deny.toml](deny.toml) and [scripts/check-licenses.py](scripts/check-licenses.py).
