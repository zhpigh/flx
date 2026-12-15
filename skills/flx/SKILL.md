---
name: flx
description: Operate the flx network control plane safely via `flxctl` CLI or native `flxctl mcp` stdio MCP server. Use for checking tunnel status, listing/importing nodes (URI, Clash, Sing-box, Shadowrocket/Surge, wg-quick), diagnosing or self-healing connectivity (`flx_heal`), inspecting or exposing zero-config Mesh ports (`flx_mesh_*`), creating intent-level or isolated local proxies (`flx_intent_connect`, `flx_create_isolated_proxy`), switching modes/nodes with 2PC confirmation, and rolling back changes.
---

# flx Agent Skill (`flxctl` & `flxctl mcp`)

`flx` is an Apache-2.0 Rust network control plane, universal P2P mesh, and self-healing connectivity engine built for human-AI co-governance.

## Golden Safety Rules for Agents

1. **Prefer Intent Connect or Isolated Local Proxy First**: When you only need to reach a target with specific region/QoS/TTL constraints, call `flx_intent_connect` (`flxctl intent connect`) or `flx_create_isolated_proxy` instead of changing the global routing mode. Both bind `127.0.0.1:<ephemeral>` or short-lived overlay leases without mutating permanent user profiles.
2. **Never Fight Pinned Endpoints or System Proxy**: Loopback (`127.0.0.1`, `::1`, `localhost`), local control-plane sockets, and major LLM API endpoints are kernel-pinned. `flx` rejects blocking/hijacking them (`exit code 4`), routes `flx_intent_connect` on pinned hosts as `direct_pinned_bypass`, blocks SSRF hosts on `sub.fetch`, and restricts `sysproxy.apply`, `sub.refresh`, and `sub.remove` strictly to `Actor::Human` (`UNAUTHORIZED` for AI actors).
3. **Always Confirm High-Impact Changes (2PC)**: Switching mode (`flx_switch_mode`) or primary node (`flx_select_node`) as an AI actor enters `PendingConfirm` with a dead-man's switch deadline (default `10s`). Verify connectivity and explicitly call `flxctl confirm <tx_id>` before expiry, or let `flx` auto-rollback cleanly.
4. **Respect `PortExposureAcl` & Taint Isolation**: `flx_mesh_expose` denies high-risk local control ports (such as `:17320`, `:22`, `:2375`, `:6443`) by default and blocks `UntrustedExternal` callers outright. Only expose explicit authenticated service ports (e.g. `:17322`).
5. **Trust End-State Truth, Never Guess**: `flx_heal` and `flx_mesh_status` only report `healthy_verified`, `direct_verified`, or `relayed_verified` after real wire probes succeed; inspect `facts.report.state` and `facts.mesh.overall_truth` honestly.
6. **Respect Human Preemption**: If a human changes mode or revokes leases, accept the new `state_version` and do not re-apply overridden leases in a loop.

## CLI Quick Reference (`flxctl`)

Always pass `--json` for machine-readable output. Standard exit codes:
- `0`: success
- `2`: invalid arguments / input
- `3`: daemon unreachable
- `4`: authentication or safety guardrail rejection

```bash
# Offline / local status & protocol capabilities check
flxctl status --offline --json
flxctl protocols --offline --json

# Start local daemon (0600 UDS + capability token)
flxctl daemon --socket /tmp/flx.sock --token-file /tmp/flx.token

# Query status & nodes against daemon
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token status --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token nodes --json

# Import nodes (Share URI, Clash YAML, Sing-box JSON, Shadowrocket/Surge .conf, wg-quick .conf, Legacy VPN)
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token import ./profile.conf --json

# Diagnose a URL or run one-click self-healing escalation ladder
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token diagnose https://example.com --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token heal 127.0.0.1:443 --timeout-ms 1500 --json

# Inspect zero-config universal Mesh, Liquid Mesh cascading egress, or expose an authenticated local port
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token mesh status --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token mesh peers --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token mesh expose 17322 --peer flx://peer/<hex> --label mgo-rpc --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token liquid status --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token liquid route github.com --qos ControlTunnel --json

# Run zero-storage pure-ciphertext self-hosted Relay & one-time pairing URIs (`flx://pair?...`)
flxctl relay --listen 127.0.0.1:0 --resume-grace-secs 30 --json
flxctl pair create --relay https://relay.example.com --ttl-secs 300 --json
flxctl pair inspect "flx://pair?relay=..." --json

# AI intent-level connection (TTL + Anti-Self-Lockout + QoS/Medium/KEX aware)
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token intent connect api.example.com:443 --qos realtime_av --ttl 120 --json

# Create an AI-isolated local proxy (HTTP CONNECT + SOCKS5) without touching global routes
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token isolated-proxy create --outbound direct --ttl 120 --reason "probe api" --json

# High-impact mode switch (2PC) + confirm / rollback / audit
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token mode global --actor ai --reason "test global" --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token confirm <tx_id> --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token rollback --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token audit --json
```

## Native MCP Server (`flxctl mcp`)

Configure your MCP client to spawn `flxctl mcp` over stdio (optionally with `--socket` and `--token-file` to connect to a running daemon, or standalone embedded mode):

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

### Exposed MCP Tools (16)

| Tool | Purpose |
|------|---------|
| `flx_status` | Read current mode, active outbound, `state_version`, pending 2PC tx, and active leases |
| `flx_list_nodes` | List imported and built-in outbound nodes |
| `flx_probe_target` | Run a live TCP connectivity probe to a host:port |
| `flx_diagnose` | Full single-URL pipeline trace (DNS/Fake-IP -> rule -> outbound -> probe -> localized advice) |
| `flx_switch_mode` | Propose a `rule`/`global`/`direct` switch (enters 2PC dead-man's switch for AI actors; supports `confirm_tx_id`) |
| `flx_select_node` | Propose switching the primary outbound node (2PC-protected for AI actors) |
| `flx_add_temp_rule` | Add a TTL-scoped overlay rule (checked against Anti-Self-Lockout pins) |
| `flx_create_isolated_proxy` | Spin up a TTL-scoped `127.0.0.1:0` HTTP CONNECT / SOCKS5 proxy bound to a specific outbound |
| `flx_rollback` | Immediately roll back to the latest (or specified) immutable snapshot |
| `flx_heal` | Run the automatic protocol escalation ladder & root-cause self-healing probe (Direct -> UDP/QUIC -> TCP+TLS -> 443 Relay, Captive Portal, PMTU, DNS heal) |
| `flx_mesh_status` | Inspect sovereign Ed25519 identity, CGNAT virtual IP, end-state link truth, debounced interface, exposed port ACL, and subnet routes |
| `flx_mesh_peers` | List discovered/configured Mesh peers with virtual IP, provider, verified link truth, and RTT |
| `flx_mesh_expose` | Expose a whitelisted local port on `flx-mesh` (enforces default-deny `PortExposureAcl` and blocks `UntrustedExternal`) |
| `flx_intent_connect` | Map an AI intent request (region, capability, QoS, medium, PQ-hybrid KEX, TTL) onto a safe isolated proxy or ephemeral lease |
| `flx_liquid_status` | Inspect Liquid Mesh trust-circle status, `share_egress` sovereignty policy, verified egress count, active pins, and hysteresis counters |
| `flx_liquid_route` | Solve optimal per-destination QoS-aware route across local direct, paired single/multi-hop peer cascades (`<= 3` hops), and legacy upstream proxies |
