# ADR-0001: Apache-2.0 Clean-Room Rust Single Core

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

Most existing desktop VPN clients wrap copyleft proxy cores (GPLv3 / AGPLv3) in heavy Electron or multi-process shells. This creates licensing contamination for commercial and embedded distribution, bloats binary/memory footprint, and fragments control-plane semantics across mismatched IPC layers.

## Decision

1. License `flx` exclusively under **Apache-2.0**.
2. Implement a clean-room Rust workspace (`flx-i18n`, `flx-core`, `flx-daemon`, `flx-cli`) with `unsafe_code = "forbid"` and zero vendored or linked code from Mihomo, sing-box, or Clash Verge Rev.
3. Enforce permissive-only supply-chain dependencies via `deny.toml` and zero-dependency `scripts/check-licenses.py` inside `just check` and CI.
4. Configure release builds with `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true`, and `panic = "abort"`, keeping the single `flxctl` binary under 12 MB and idle daemon RSS under 25 MB.

## Consequences

- Full commercial, open-source, and embedded distribution freedom without copyleft contagion.
- Slightly more upfront clean-room implementation effort for parsers and protocol adapters, rewarded by predictable performance, tiny footprint, and complete control over AI safety semantics.
