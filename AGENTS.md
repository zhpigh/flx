# AGENTS.md — flx Engineering & RSI Governance

## 1. Single Completion Gate

Every change MUST pass the single completion gate before commit, push, or PR review:

```bash
just check
```

`just check` runs, in order:
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo test --workspace`
4. License supply-chain gate (`cargo deny check licenses` when installed + `python3 scripts/check-licenses.py`)
5. Architecture 7-crate DAG & file line-limit guard (`bash scripts/check-architecture.sh --selftest && bash scripts/check-architecture.sh`)
6. i18n static parity, exhaustive enum & 26-pack repo-root load gate (`cargo test -p flx-i18n` + `python3 scripts/sync-locales.py --check`)
7. Cross-platform native shell & packaging gate (`python3 packaging/scripts/verify-platform-shells.py --check --selftest`)
8. Real C11 `flx-ffi` static link & execution harness (`bash scripts/test-ffi-c-harness.sh`)

Never bypass git hooks (`--no-verify`), never silence clippy warnings with blanket `#[allow(...)]`, and never claim completion before `just check` exits `0`.

## 2. Hard Invariants

- **License Redline (Apache-2.0)**: All first-party code is `Apache-2.0`. Dependencies MUST match the permissive allowlist in `deny.toml`. Any `GPL`, `AGPL`, `LGPL`, or `SSPL` dependency is strictly forbidden. Never copy, vendor, or link Mihomo, sing-box, or Clash Verge Rev code.
- **Strict One-Way 7-Crate DAG**:
  - `flx-i18n` -> (no internal deps)
  - `flx-core` -> `flx-i18n`
  - `flx-proto` -> `flx-core`, `flx-i18n`
  - `flx-capture` -> `flx-core`, `flx-proto`, `flx-i18n`
  - `flx-daemon` -> `flx-core`, `flx-proto`, `flx-capture`, `flx-i18n`
  - `flx-cli` -> `flx-daemon`, `flx-core`, `flx-proto`, `flx-capture`, `flx-i18n`
  - `flx-ffi` -> `flx-daemon`, `flx-core`, `flx-proto`, `flx-capture`, `flx-i18n` (no crate may depend on `flx-ffi`)
- **File Size Cap**: Every non-generated Rust source file under `crates/**/*.rs` MUST be **<= 400 lines**. Split cohesive submodules early rather than letting files grow monolithic.
- **Zero Unsafe Code**: All 6 core/data/control/CLI crates enforce `unsafe_code = "forbid"`. Only the thin `extern "C"` boundary in `crates/flx-ffi/src/lib.rs` may use `unsafe`, with mandatory `// SAFETY:` comments and `catch_unwind`.
- **Real Behavior Over Mocks**: Never fake test results with stubbed/mocked control planes, mocked dead-man's switch timers, or mocked sockets. Use real async timers, real local TCP/HTTP listeners, real Unix Domain Sockets, and real stdio MCP subprocesses.
- **Two-Layer Envelope & Test Discipline**: CLI/MCP responses separate the machine-stable layer (`ok`, stable `code`, `step_id`, `retryable`, `facts`, `active_locale`, `message_key`, `params`) from the human presentation layer (`message`, `next_action`, `diagnostic`). Business/protocol/safety tests MUST assert only `code` and `facts`, never natural-language substrings; copy accuracy is enforced solely by `flx-i18n` gates.
- **Resource-Safe Local Builds**: `justfile` and `scripts/bench-stage1.sh` default to `CARGO_BUILD_JOBS=2` and `RUST_TEST_THREADS=2` to prevent swap thrashing.
- **Same-PR Doc Sync**: Architectural, protocol, guardrail, or CLI/MCP changes MUST update `docs/architecture/overview.md`, relevant `docs/adr/*`, `README.md`, or `skills/flx/SKILL.md` in the same PR.

## 3. AI Control-Plane Safety Rules

All AI-initiated control-plane mutations MUST obey the 4 kernel guardrails in `crates/flx-core/src/safety/`:
1. **Anti-Self-Lockout Pin**: Loopback, local control-plane UDS, and pinned LLM API endpoints cannot be overridden or blocked by AI rules.
2. **2PC + Dead-Man's Switch**: High-impact mutations enter `PendingConfirm(deadline)` with an immutable snapshot and auto-rollback if unconfirmed before expiry.
3. **Ephemeral TTL Overlay**: AI rules and leases live in an expiring overlay and never mutate the human's permanent profile.
4. **Human Preemption + Audit Ledger**: Human actions (`Actor::Human`) preempt conflicting AI leases immediately; every mutation appends an immutable audit record with monotonic `state_version`.

## 4. Parallel Ownership & Repo Hygiene

- Respect branch ownership boundaries (`design/` and `docs/design/` are owned by the design-system track; do not touch them from core PRs).
- Record recurring failure modes in `LESSONS.md`. Any lesson seen **3×** MUST be promoted into an automated test or CI guard script.
