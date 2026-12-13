---
name: flx
description: Operate the flx network control plane safely via `flxctl` CLI or native `flxctl mcp` stdio MCP server. Use for checking tunnel status, listing/importing nodes, diagnosing a URL, creating TTL-scoped isolated local proxy ports, adding temporary routing rules, switching modes/nodes with 2PC confirmation, and rolling back changes.
---

# flx Agent Skill (`flxctl` & `flxctl mcp`)

`flx` is an Apache-2.0 Rust network control plane built for human-AI co-governance.

## Golden Safety Rules for Agents

1. **Prefer Isolated Local Proxy First**: When you only need to reach a target via a specific outbound node, create a TTL-scoped isolated proxy (`flxctl isolated-proxy create` or MCP `flx_create_isolated_proxy`) instead of changing the global routing mode. It binds `127.0.0.1:<ephemeral>` without touching the host routing table.
2. **Never Fight Pinned Endpoints**: Loopback (`127.0.0.1`, `::1`, `localhost`), local control-plane sockets, and major LLM API endpoints are kernel-pinned. Do not attempt to route or block them; `flx` will reject the mutation (`exit code 4`).
3. **Always Confirm High-Impact Changes (2PC)**: Switching mode (`flx_switch_mode`) or primary node (`flx_select_node`) as an AI actor enters `PendingConfirm` with a dead-man's switch deadline (default `10s`). Verify connectivity (e.g. `flx_probe_target`) and explicitly call `flxctl confirm <tx_id>` before the deadline, or let `flx` auto-rollback cleanly.
4. **Always Set Minimal TTLs & Clear Reasons**: Every temporary rule (`flx_add_temp_rule`) and isolated proxy lives in an ephemeral overlay and expires automatically. Always supply `--reason` so the audit log explains why the action happened.
5. **Respect Human Preemption**: If a human changes mode or revokes leases, accept the new `state_version` and do not re-apply overridden leases in a loop.

## CLI Quick Reference (`flxctl`)

Always pass `--json` for machine-readable output. Standard exit codes:
- `0`: success
- `2`: invalid arguments / input
- `3`: daemon unreachable
- `4`: authentication or safety guardrail rejection

```bash
# Offline / local status check
flxctl status --offline --json

# Start local daemon (0600 UDS + capability token)
flxctl daemon --socket /tmp/flx.sock --token-file /tmp/flx.token

# Query status & nodes against daemon
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token status --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token nodes --json

# Import nodes from URI or Clash/Sing-box file
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token import "vless://uuid@example.com:443?security=reality#hk-01" --json

# Diagnose a single URL end-to-end
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token diagnose https://example.com --json

# Create an AI-isolated local proxy (HTTP CONNECT + SOCKS5) without touching global routes
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token isolated-proxy create --outbound direct --ttl 120 --reason "probe api" --json

# High-impact mode switch (2PC) + confirm
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token mode global --actor ai --reason "test global" --json
flxctl --socket /tmp/flx.sock --token-file /tmp/flx.token confirm <tx_id> --json

# Roll back to previous snapshot or inspect audit log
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

### Exposed MCP Tools (9)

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
