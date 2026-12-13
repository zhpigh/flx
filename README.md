# flx

> **Apache-2.0 clean-room Rust VPN & programmable network control plane built for both humans and AI agents.**
>
> **面向未来的、人与 AI 共治的 Apache-2.0 纯 Rust 单内核网络与代理控制平面。**

[English](#why-flx) | [中文说明](#中文简介) | [Architecture](docs/architecture/overview.md) | [AI Skill](skills/flx/SKILL.md)

---

## Why flx

Traditional VPN clients wrap copyleft cores in heavy desktop shells and assume only humans click buttons. `flx` starts from a clean-room **Apache-2.0** Rust single core (`unsafe_code = "forbid"`) with built-in **kernel-level AI safety guardrails**, a **two-layer machine/human response envelope**, **global all-language i18n (LTR + RTL)**, **tri-state theme (`system` / `light` / `dark`)**, and a **native stdio MCP server (`flxctl mcp`)** inside one lightweight binary.

### Six Core Domains

1. **Zero-Friction Config & Lossless Import** — Safe defaults (`mode = Rule`, `capture = TunAuto`, `fake_ip = true`, `sniffing = true`, `kill_switch = true`, `theme = System`, `locale = system`) plus lossless parsers for `vless://`, `hysteria2://`, `ss://`, `trojan://`, `socks5://`, `http://`, Clash YAML, and Sing-box JSON.
2. **Compiled Routing Engine & Selective Invalidation** — Reverse-label domain trie, IPv4/IPv6 CIDR, boolean combinators (`And`/`Or`/`Not`), and selective connection invalidation that only interrupts connections whose outbound decision actually changed.
3. **Fake-IP & Protocol Sniffing** — `198.18.0.0/16` pool with reserved offsets (`+1` TUN, `+2` DNS, `+3` Local Proxy, `+4` Reject) and lightweight TLS SNI, HTTP `Host`, and QUIC Initial sniffers.
4. **Orthogonal Outbound Pipeline & Single-URL Diagnostics** — Clean `Outbound` / `Transport` traits (`Direct`, `Reject`, `Socks5`, `HttpConnect`, plus Stage 2 P0 protocol descriptors) and full-pipeline `flxctl diagnose <url>`.
5. **Four Kernel-Level AI Safety Guardrails** — Enforced in Rust, never just prompts:
   - **Anti-Self-Lockout Pin**: Loopback, local control plane, and major LLM API endpoints cannot be blocked or hijacked by AI rules.
   - **2PC + Dead-Man's Switch**: High-impact AI changes create an immutable snapshot and auto-rollback if unconfirmed before deadline (default `10s`).
   - **Ephemeral TTL Overlay**: AI rules and mode leases expire automatically without mutating the human's permanent profile.
   - **Human Preemption + Redacted Audit Ledger**: Human actions preempt conflicting AI leases instantaneously; every change writes a monotonic-versioned, secret-redacted audit entry.
6. **AI Isolated Local Proxy** — Spins up a TTL-scoped `127.0.0.1:0` HTTP `CONNECT` + SOCKS5 listener bound to a chosen outbound without touching the host routing table.

---

## Quick Start

### CLI (`flxctl`)

```bash
# Build & verify everything via the single completion gate
just check

# Check offline status (two-layer machine + human JSON envelope)
flxctl status --offline --json

# Start the 0600 UDS daemon with capability token auth
flxctl daemon --socket /tmp/flx.sock --token-file /tmp/flx.token

# Import a node, diagnose a URL, or spin up an AI-isolated local proxy
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token import "socks5://127.0.0.1:1080#local-socks" --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token diagnose https://example.com --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token isolated-proxy create --outbound direct --ttl 60 --reason "probe" --json

# Tri-state theme & global locale preferences
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token theme dark --json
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

Exposes 9 typed tools: `flx_status`, `flx_list_nodes`, `flx_probe_target`, `flx_diagnose`, `flx_switch_mode`, `flx_select_node`, `flx_add_temp_rule`, `flx_create_isolated_proxy`, and `flx_rollback`.

---

## Architecture

```mermaid
flowchart TD
    CLI["flx-cli (flxctl + flxctl mcp)"] --> DAEMON["flx-daemon (0600 UDS JSON-RPC 2.0 + Capability Token)"]
    DAEMON --> CORE["flx-core (Config, Routing Trie, Fake-IP/Sniffer, Outbound/Diagnose, 4 AI Guardrails, Isolated Proxy)"]
    CORE --> I18N["flx-i18n (Global BCP-47 Registry + Embedded en/zh-Hans + External JSON Hot-Loader)"]
    DAEMON --> I18N
    CLI --> I18N
```

See [docs/architecture/overview.md](docs/architecture/overview.md) and ADRs under `docs/adr/`.

---

## Measured Stage 1 Metrics

Measured by `bash scripts/bench-stage1.sh` (release profile: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`):

| Metric | Target Redline | Measured (macOS arm64) |
|--------|---------------|------------------------|
| Single binary `flxctl` disk size | `< 12.0 MB` | **`0.90 MB`** (`941,216 bytes`) |
| `flxctl --version` cold start (median / P95) | `< 100 ms` (`< 10 ms` goal) | **`6.06 ms`** / **`17.62 ms`** |
| `flxctl status --offline --json` cold start (median / P95) | `< 100 ms` | **`11.43 ms`** / **`44.73 ms`** |
| `flxctl daemon` idle RSS | `< 25.0 MB` | **`2.09 MB`** (`2,144 KB`) |

---

## 中文简介

`flx` 是一个从零构建、严格遵守 **Apache-2.0** 协议的纯 Rust 单内核代理与网络控制平面（严禁引入任何 GPL/AGPL/LGPL/SSPL 依赖及第三方代理内核代码）。

- **人机共治**：四大内核级 AI 安全护栏（防自锁钉死通道、两阶段提交 + 失联自动回滚、TTL 临时覆盖层、人类绝对抢占 + 脱敏审计日志）+ AI 专属隔离本地代理端口。
- **第一天即全球化**：内置紧凑全球 BCP-47 语种注册表（含 LTR/RTL 方向与多级 Fallback 链）、编译期嵌入 `en` / `zh-Hans`、运行时热加载外部世界语种 JSON 包，默认跟随系统语言，并内置 `system` / `light` / `dark` 三态主题偏好。
- **双层响应信封**：CLI 与 MCP 严格分离「机器稳定层（英文稳定 `code` + `facts`）」与「人类展示层（本地化 `message` + `next_action`）」，兼顾 Agent 确定性与人类可读性。

## License

Licensed under the [Apache License, Version 2.0](LICENSE). All transitive dependencies are verified against the permissive allowlist in [deny.toml](deny.toml) and [scripts/check-licenses.py](scripts/check-licenses.py).
