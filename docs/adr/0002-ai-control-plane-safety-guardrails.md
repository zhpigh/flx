# ADR-0002: Kernel-Level AI Control-Plane Safety Guardrails

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

When AI agents diagnose or repair network connectivity, a single bad route switch or reject rule can sever the agent's own LLM API connection or lock the human user out of their network permanently. Prompt-only safety instructions are insufficient; safety must be enforced in the Rust core.

## Decision

Implement four non-bypassable guardrails inside `flx-core::safety`:

1. **Anti-Self-Lockout Pin**: Default pin set protects loopback (`127.0.0.0/8`, `::1`, `localhost`), local control-plane endpoints, and major LLM API domains (`api.openai.com`, `api.anthropic.com`, `generativelanguage.googleapis.com`, etc.). Any AI rule or mutation that targets or blocks a pinned endpoint is rejected at the kernel boundary.
2. **Two-Phase Commit + Dead-Man's Switch**: High-impact AI mutations (mode switch, primary node switch) snapshot current state and enter `PendingConfirm(deadline)`. An async background watchdog unconditionally restores the pre-change snapshot and logs an audit entry if `confirm(tx_id)` does not arrive before the deadline (default 10s).
3. **Ephemeral TTL Overlay**: AI rules and mode leases live in a time-bounded overlay rather than mutating the human's persistent profile, auto-expiring when TTL elapses.
4. **Human Preemption + Audit Ledger**: Any `Actor::Human` mutation immediately preempts conflicting AI leases and pending AI transactions. Every control-plane state change writes an immutable audit record with monotonic `state_version`, `actor_id`, `reason`, `snapshot_id`, and `before`/`after` summary.

In addition, AI agents can request an **isolated local proxy port** (`127.0.0.1:0`, HTTP CONNECT + SOCKS5, TTL-scoped) to test or route their own traffic without modifying global routing.

## Consequences

- Agents can safely self-heal and test routes with bounded blast radius.
- Humans retain absolute authority and full forensic visibility over every AI network action.
