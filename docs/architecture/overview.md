# flx Architecture Overview (Stage 1)

`flx` is an Apache-2.0, clean-room Rust single-core VPN & programmable network control plane designed for both **humans** and **AI agents**.

## 1. Layered Workspace Architecture (Strict One-Way DAG)

```
┌─────────────────────────────────────────────────────────────┐
│  flx-cli (single binary `flxctl` + built-in `flxctl mcp`)  │
└──────────────────────────┬──────────────────────────────────┘
                           ▼
┌─────────────────────────────────────────────────────────────┐
│  flx-daemon (0600 UDS JSON-RPC 2.0 + Capability Token Auth) │
└──────────────────────────┬──────────────────────────────────┘
                           ▼
┌─────────────────────────────────────────────────────────────┐
│  flx-core (Config/Import, Trie Routing, Fake-IP/Sniffing,  │
│            Outbound/Diagnose, 4 AI Guardrails, Isolated    │
│            Local Proxy)                                     │
└──────────────────────────┬──────────────────────────────────┘
                           ▼
┌─────────────────────────────────────────────────────────────┐
│  flx-i18n (Compiled en / zh-Hans JSON dictionaries +       │
│            MessageKey + LocalizedMessage triple)            │
└─────────────────────────────────────────────────────────────┘
```

Every dependency edge is statically enforced in CI by `scripts/check-architecture.sh`:
- `flx-i18n`: zero internal crate dependencies.
- `flx-core`: depends only on `flx-i18n` (no GUI, no daemon/CLI assumptions).
- `flx-daemon`: depends only on `flx-core` and `flx-i18n`.
- `flx-cli`: depends only on `flx-daemon`, `flx-core`, and `flx-i18n`.

## 2. Six Core Domains in `flx-core`

1. **Zero-Friction Config & Lossless Import (`config/`)**
   - Opinionated safe defaults: `mode = Rule`, `capture = TunAuto`, `fake_ip = true`, `sniffing = true`, `kill_switch = true`.
   - Parses standard share URIs (`vless://`, `hysteria2://`, `ss://`, `trojan://`, `socks5://`, `http://`), Clash YAML proxy lists, and Sing-box JSON outbounds cleanly without vendoring third-party cores.
2. **Compiled Routing Engine & Selective Invalidation (`routing/`)**
   - Reverse-label domain suffix trie (`DomainSuffix`), exact match (`DomainExact`), keyword match (`DomainKeyword`), IPv4/IPv6 CIDR match, and boolean combinators (`And` / `Or` / `Not`).
   - Selective connection invalidation compares previous vs. new routing decisions across active connections and returns **only** connection IDs whose target outbound actually changed — preserving unaffected video calls and long-lived streams.
3. **Fake-IP & Protocol Sniffing (`dns/`)**
   - Default `198.18.0.0/16` Fake-IP pool with fixed reserved offsets: `+1` TUN, `+2` DNS, `+3` Local Proxy, `+4` Reject.
   - Zero-heavy-dependency binary sniffer extracting TLS `ClientHello` SNI, HTTP `Host`, and QUIC Initial hooks.
4. **Orthogonal Outbound Pipeline & Single-URL Diagnostics (`outbound/`, `diagnose/`)**
   - Clean `Outbound` / `Transport` trait abstraction with live `Direct`, `Reject`, `Socks5`, and `HttpConnect` implementations, plus strongly-typed descriptors ready for Stage 2 P0 protocols (`VLESS+Reality`, `Hysteria2`, `SS2022`, `WireGuard`).
   - End-to-end single-URL `DiagnoseReport`: DNS / Fake-IP resolution -> matched rule -> selected outbound -> live TCP probe -> localized root-cause guidance.
5. **Four Kernel-Level AI Safety Guardrails (`safety/`)**
   - Anti-Self-Lockout Pinning (loopback, control plane, LLM API endpoints).
   - Two-Phase Commit (`PendingConfirm(deadline)`) + async Dead-Man's Switch auto-rollback.
   - Ephemeral TTL Overlay isolating AI leases from the human's permanent profile.
   - Instant Human Preemption (`Actor::Human`) + monotonic-versioned immutable Audit Ledger.
6. **AI Isolated Local Proxy (`isolated_proxy/`)**
   - Binds an ephemeral `127.0.0.1:0` TCP listener supporting HTTP `CONNECT` and SOCKS5 forwarding traffic to a chosen outbound with TTL auto-reclaim — without mutating the system routing table.

## 3. Local Security Control Plane (`flx-daemon`) & Human/AI Interface (`flx-cli`)

- `flx-daemon` exposes JSON-RPC 2.0 over a `0600` Unix Domain Socket protected by a short-lived capability token and monotonic `state_version` for incremental UI/agent diffing.
- `flxctl` provides fast synchronous CLI startup (constructing an async runtime only when required), consistent exit codes (`0`, `2`, `3`, `4`), `--json` machine output, localized human output, and a built-in stdio MCP server (`flxctl mcp`) exposing 9 typed tools.
