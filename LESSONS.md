# LESSONS.md — flx Structured Engineering Ledger

A living ledger of hard-won operational and engineering lessons.

## Promotion Policy (RSI Rule)

- Every entry MUST include **Rule**, **Reason**, **Evidence**, and **Seen N× (dates)**.
- Once a lesson reaches **Seen 3×**, it MUST be promoted into an automated guard test, linter rule, or CI script (and marked `Status: Promoted -> <guard path>`).

---

## Active Entries

### L-001: Never introduce copyleft dependencies or vendor third-party proxy cores
- **Rule**: Every crate in `Cargo.lock` must pass SPDX permissive allowlist verification (`Apache-2.0`, `MIT`, `BSD-*`, `ISC`, `Unicode-3.0`, `Zlib`, `CDLA-Permissive-2.0`, `BSL-1.0`, `0BSD`). Never copy or link GPL/AGPL/LGPL/SSPL code.
- **Reason**: `flx` is an Apache-2.0 clean-room single core; a single transitive copyleft dependency contaminates distribution rights.
- **Evidence**: `deny.toml`, `scripts/check-licenses.py`, `docs/adr/0001-apache2-rust-single-core.md`.
- **Seen**: 1× (2026-12-14)
- **Status**: Enforced proactively via `just check-licenses`

### L-002: Keep CLI cold-start synchronous until async runtime is required
- **Rule**: Do not annotate `flxctl`'s `main()` with `#[tokio::main]` unconditionally; construct a minimal Tokio runtime only for subcommands that perform async I/O (`daemon`, UDS RPC calls, `diagnose`, `mcp`).
- **Reason**: Spinning up a multi-threaded Tokio runtime on `--version` or `--offline` adds latency and RSS overhead.
- **Evidence**: `crates/flx-cli/src/main.rs`, `scripts/bench-stage1.sh`.
- **Seen**: 1× (2026-12-14)
- **Status**: Active

### L-003: Keep every `.rs` source file <= 400 lines
- **Rule**: Split cohesive logic into focused submodules before a file approaches 400 lines.
- **Reason**: Small, single-responsibility files prevent monolithic drift and keep code review and AI context windows sharp.
- **Evidence**: `scripts/check-architecture.sh`.
- **Seen**: 1× (2026-12-14)
- **Status**: Enforced proactively via `just check-arch`

### L-004: Parse macOS `.GlobalPreferences.plist` (`bplist00`) in-process instead of spawning `defaults`
- **Rule**: Read `AppleLanguages` directly from `~/Library/Preferences/.GlobalPreferences.plist` via pure-Rust `bplist00` decoding, falling back to `defaults` only when absent.
- **Reason**: Spawning `defaults read -g AppleLanguages` added ~105 ms per CLI invocation whenever `LANG`/`LC_ALL` were unset, breaking the < 100 ms cold-start redline.
- **Evidence**: `crates/flx-i18n/src/macos_locale.rs`, `scripts/bench-stage1.sh`.
- **Seen**: 1× (2026-12-14)
- **Status**: Active (guarded by `scripts/bench-stage1.sh`)
