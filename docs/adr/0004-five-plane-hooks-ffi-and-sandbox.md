# ADR 0004: Five-Plane Isomorphic Hooks, Cross-Platform C-ABI (`flx-ffi`), and Bounded-Fuel Script Sandbox

- **Status**: Accepted
- **Date**: 2026-12-14

## Context

To close Wave 4 and unify `flx` across all native platform shells (iOS/tvOS/macOS, Android, HarmonyOS NEXT, Windows, Linux, OpenWrt/RouterOS, browser extensions) as well as the five-plane agent ecosystem (`ori · emo · flx · mgo · sen`), the core requires:
1. A real, compile-and-link-verified C11/C++ static & dynamic ABI crate (`flx-ffi`) aligned 1:1 with `packaging/ffi/flx_core.h` without compromising `unsafe_code = "forbid"` in any core/protocol/daemon crate.
2. Enterprise VPN framing (OpenVPN `.ovpn` + UDP/TCP control/data frames, OpenConnect CSTP + XML auth, IKEv2 RFC 7296, SSH `direct-tcpip`, Snell, NaiveProxy, Mieru, TrustTunnel) and an orthogonal P2P Mesh overlay (Tailscale/Headscale, EasyTier/ZeroTier) with zero GPL contamination.
3. A deterministic, bounded-fuel sandbox script engine for programmable rules/DNS/scene policies with zero heavy runtime bloat (no V8/LuaJIT/QuickJS).
4. Backwards-compatible five-plane metadata (`client_plane`, `qos_class`, `trust`), a kernel-enforced `UntrustedExternal` taint guard, 6-tier authoritative themes, and anti-collusion `origin/master` CI guards.

## Decisions

### 1. Isolated Thin C-ABI Crate (`crates/flx-ffi`) & 7-Crate Strict One-Way DAG
- `flx-ffi` compiles to `["staticlib", "cdylib", "rlib"]` and exports every `FLX_API` symbol declared in `packaging/ffi/flx_core.h` (`flx_abi_version`, `flx_engine_create`, `flx_engine_destroy`, `flx_tunnel_set_protect_callback`, `flx_tunnel_start_with_fd`, `flx_tunnel_stop`, `flx_engine_handle_rpc`, `flx_string_free`, `flx_json_buffer_free`).
- All `unsafe` pointer dereferences are isolated strictly inside `crates/flx-ffi/src/lib.rs` with explicit `// SAFETY:` comments, NULL/UTF-8 validation, and `std::panic::catch_unwind` preventing any unwind across the FFI boundary.
- All other 6 crates (`flx-i18n`, `flx-core`, `flx-proto`, `flx-capture`, `flx-daemon`, `flx-cli`) retain `unsafe_code = "forbid"`.
- `scripts/check-architecture.sh` enforces the 7-crate one-way DAG (`flx-ffi` may depend on core/proto/capture/daemon/i18n; no crate may reverse-depend on `flx-ffi`) and the `<= 400` line cap on every `.rs` file.
- `scripts/test-ffi-c-harness.sh` compiles and executes a real C11 program linked against `libflx_ffi.a` in `just check` and GitHub Actions CI.

### 2. Zero-GPL Enterprise VPN Codecs & Orthogonal Global P2P Mesh (`flx-proto`)
- Clean-room Apache-2.0 parsers and wire codecs cover OpenVPN, OpenConnect CSTP/XML (with DTD/XXE rejection), IKEv2 (RFC 7296), plus strongly-typed URI/node descriptors for SSH `direct-tcpip`, Snell, NaiveProxy, Mieru, and TrustTunnel — all enforcing L-007 length-bounds and overflow checks before slicing/allocating.
- `MeshOverlay` (`mesh.rs`) runs orthogonally to exit VPNs: MagicDNS suffixes (`*.ts.net` / custom tailnets) and CGNAT `100.64.0.0/10` peers route directly or fail over to DERP relays while returning `None` for normal internet destinations so exit routing never conflicts.

### 3. Pure-Rust Bounded-Fuel Sandbox Script Engine (`flx-core::script`)
- Zero external dependencies; enforces static and runtime hard budgets (`max_script_bytes = 16 KiB`, `max_alloc_bytes = 64 KiB`, `max_depth = 32`, `max_fuel = 10_000`) and exposes only pure read-only predicates (`domain_suffix`, `domain_exact`, `domain_keyword`, `cidr`, `qos`, `scene`, `plane`, `hour_in`).
- Zero filesystem, network, or environment access; `eval_or_fallback` isolates errors (including infinite-loop `FuelExhausted`) safely to the default routing decision without interrupting forwarding.

### 4. Five-Plane Isomorphic Metadata, UntrustedExternal Taint Guard & 6-Tier Themes
- `client_plane` (`ori | emo | flx | mgo | sen | user`), `qos_class` (`signaling | realtime_av | spatial_sensor | control_tunnel | database_long_lived | object_stream | bulk`), and `trust` (`trusted_user | untrusted_external`) propagate backwards-compatibly through `RouteQuery`, `TempRuleLease`, `IsolatedProxyInfo`, `AuditEntry`, daemon RPC, and `flxctl mcp`.
- `UntrustedExternal` requests are blocked at the kernel boundary from mutating permanent profiles, disarming Kill Switch, preempting as `Human`, switching global mode/node, or requesting ephemeral TTLs `> 300s`, and are forced into AI overlay isolation subject to Anti-Self-Lockout pins.
- `ThemePreference` (`ThemeMode`) supports all 6 authoritative themes (`system | light | dark | midnight | warm-paper | high-contrast`), preserving persisted `system` intact across OS appearance derivation.

### 5. Anti-Collusion Baseline CI Guard
- Pull requests targeting `master` fetch `origin/${{ github.base_ref || 'master' }}` and run baseline `check-licenses.py` and `check-architecture.sh` via `git archive` against the PR workspace, preventing a PR from weakening its own license, DAG, or line-cap guards.

## Consequences
- Every native platform bridge can link a verified `libflx_ffi.a` / `libflx_ffi.dylib` / `libflx_ffi.so` backed by real C11 CI testing.
- Release binary size (`flxctl`), cold-start latency, and idle daemon RSS remain far below redlines while adding full P1/P2 protocols, Mesh, sandbox scripting, and five-plane taint isolation.
