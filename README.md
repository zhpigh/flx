# flx

> **Apache-2.0 clean-room Rust VPN & programmable network control plane built for both humans and AI agents.**
>
> **面向未来的、人与 AI 共治的 Apache-2.0 纯 Rust 单内核网络与代理控制平面。**

[English](#why-flx) | [中文说明](#中文简介) | [Architecture](docs/architecture/overview.md) | [ADRs](docs/adr/) | [AI Skill](skills/flx/SKILL.md)

---

## Why flx

Traditional VPN clients wrap copyleft cores in heavy desktop shells and assume only humans click buttons. `flx` is a clean-room **Apache-2.0** Rust single core (`unsafe_code = "forbid"` across all 6 core/data/control/CLI crates, with a thin panic-safe `flx-ffi` C11 ABI library) featuring:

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

# Full single completion gate (fmt, clippy, workspace tests, licenses, 7-crate DAG,
# 26-pack i18n, 200-locale sync, native platform shells, real C11 FFI link & run)
just check

# Release binary size, cold-start latency, and idle daemon RSS benchmark
just bench

# Check offline status & full protocol capability inventory (two-layer JSON envelope)
flxctl status --offline --json
flxctl protocols --offline --json

# Start the 0600 UDS daemon with capability token auth (optional loopback Mixed inbound)
flxctl daemon --socket /tmp/flx.sock --token-file /tmp/flx.token --mixed-listen 127.0.0.1:7890

# Import nodes, diagnose a URL, or spin up an AI-isolated local proxy
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token import "socks5://127.0.0.1:1080#local-socks" --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token diagnose https://example.com --json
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

Exposes 9 typed tools (`flx_status`, `flx_list_nodes`, `flx_probe_target`, `flx_diagnose`, `flx_switch_mode`, `flx_select_node`, `flx_add_temp_rule`, `flx_create_isolated_proxy`, `flx_rollback`) with optional five-plane `client_plane` / `qos_class` / `trust` parameters.

---

## Architecture (Strict 7-Crate One-Way DAG)

```mermaid
flowchart TD
    CLI["flx-cli (flxctl + flxctl mcp)"] --> DAEMON["flx-daemon (0600 UDS JSON-RPC 2.0 + Capability Token)"]
    FFI["flx-ffi (C11/C++ staticlib/cdylib -> packaging/ffi/flx_core.h)"] --> DAEMON
    DAEMON --> CAPTURE["flx-capture (Mixed Inbound, Selective Invalidation, TUN/L3, SysProxy, KillSwitch, Scene)"]
    DAEMON --> PROTO["flx-proto (P0 + P1/P2 Enterprise, Orthogonal Mesh, DNS, .flxgeo, EWMA)"]
    CAPTURE --> PROTO
    CAPTURE --> CORE["flx-core (Config/6 Themes, Trie Routing, Script Sandbox, Five-Plane Taint Guard, 4 AI Guardrails, Isolated Proxy)"]
    PROTO --> CORE
    CORE --> I18N["flx-i18n (200-Locale BCP-47 Registry + Embedded en/zh-Hans + 26-Pack Hot-Loader)"]
```

See [docs/architecture/overview.md](docs/architecture/overview.md) and ADRs under `docs/adr/` (including [ADR 0004: Five-Plane Hooks, FFI & Script Sandbox](docs/adr/0004-five-plane-hooks-ffi-and-sandbox.md)).

---

## Measured Wave 4 Metrics

Measured locally by `CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2 bash scripts/bench-stage1.sh` (release profile: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`):

| Metric | Target Redline | Measured (macOS arm64) |
|--------|---------------|------------------------|
| Single binary `flxctl` disk size | `< 12.0 MB` (`< 3 MB` goal) | **`1.87 MB`** (`1,956,320 bytes`) |
| `flxctl --version` cold start (median / P95) | `< 100 ms` | **`10.55 ms`** / **`41.60 ms`** |
| `flxctl status --offline --json` cold start (median / P95) | `< 100 ms` | **`8.31 ms`** / **`19.95 ms`** |
| `flxctl daemon` idle RSS | `< 25.0 MB` | **`2.58 MB`** (`2,640 KB`) |
| `flx-ffi` real C11 static link & execution harness | Exit `0` | **PASS** (`ABI 0x00010000`) |

---

## 中文简介

`flx` 是一个从零构建、严格遵守 **Apache-2.0** 协议的纯 Rust 单内核代理与网络控制平面（零 GPL/AGPL/LGPL/SSPL 依赖、零第三方代理内核代码）。

- **全协议 + 独立正交 Mesh + 有界脚本沙盒**：覆盖 P0 现代协议（VLESS/Vision、Hysteria2、TUIC v5、SS2022、Trojan、WireGuard/AmneziaWG、VMess AEAD、AnyTLS、MASQUE、多跳链式）、P1/P2 企业协议（OpenVPN、OpenConnect、IKEv2、SSH Tunnel、Snell、NaiveProxy、Mieru、TrustTunnel）、独立正交 P2P Mesh（Tailscale/Headscale、EasyTier/ZeroTier + MagicDNS + DERP 回退），以及零重依赖纯 Rust 有界燃料沙盒脚本引擎。
- **人机共治与五件套同构**：四大内核级 AI 安全护栏 + 五件套（`ori · emo · flx · mgo · sen`）`client_plane` / `qos_class` / `trust` 同构字段与 `UntrustedExternal` 污点护栏 + AI 隔离代理端口 + 原生 9 工具 MCP 服务器。
- **全终端原生 + 6 档主题 + 200 语种全球化**：通过 `crates/flx-ffi` 真实 C11 ABI 静态/动态库统一驱动 4 桌面 / 3 手机 / 路由器 / 电视 / 4 浏览器扩展；内核同步 6 档权威主题（`system | light | dark | midnight | warm-paper | high-contrast`）与 200 语种注册表（26 份完整语言包含 4 个 RTL）。

## License

Licensed under the [Apache License, Version 2.0](LICENSE). All transitive dependencies are verified against the permissive allowlist in [deny.toml](deny.toml) and [scripts/check-licenses.py](scripts/check-licenses.py).
