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

### L-005: Evaluate compiled `RuleExpr` against pinned endpoints — never recurse syntactically through `Not`
- **Rule**: Guardrail validation (`AntiSelfLockoutPins::conflicts_with_expr`) MUST compile `RuleExpr` and evaluate it against every pinned domain and loopback IP/CIDR, and `RoutingEngine::resolve` MUST enforce defense-in-depth so AI overlay rules can never match pinned endpoints.
- **Reason**: Syntactically recursing `RuleExpr::Not(inner) => conflicts_with_expr(inner)` inverted negation semantics, allowing `Not(DomainExact("nonpinned.example"))` to bypass the Anti-Self-Lockout guardrail and block `api.openai.com` and `127.0.0.1`.
- **Evidence**: Independent PR #2 audit (`ctx_09f1bdb6b85b`); regression test `regression_p1_1_not_and_combinators_cannot_bypass_anti_self_lockout_or_routing` in `crates/flx-core/tests/safety_and_proxy_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by unit & routing defense-in-depth tests

### L-006: Restore pre-2PC snapshot on human preemption and never persist unconfirmed 2PC state to disk
- **Rule**: `preempt_ai_state` MUST restore `mode`/`selected_outbound` from `tx.snapshot_id` before clearing `pending_tx`; high-impact human mutations MUST preempt and read baseline inside a single write lock; `persist_if_configured` MUST write the confirmed snapshot's `mode`/`selected_outbound` whenever `pending_tx.is_some()`.
- **Reason**: Clearing `pending_tx` without rolling back locked unconfirmed AI mutations permanently, and saving `st.profile` during a pending 2PC window leaked unconfirmed AI mode changes to `profile.json`.
- **Evidence**: Independent PR #2 audit (`ctx_09f1bdb6b85b`); regression test `regression_p1_2_human_preemption_and_disk_isolation_under_pending_2pc` in `crates/flx-core/tests/safety_and_proxy_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by regression tests in `safety_and_proxy_e2e.rs`

### L-007: Validate wire lengths, arithmetic overflow, and remaining capacity before slicing or allocating in network decoders
- **Rule**: Under `panic = "abort"`, every untrusted wire decoder (VMess, WebSocket, Hysteria2, DoH, HTTPUpgrade, `.flxgeo`) MUST verify explicit upper bounds, `checked_add`/`checked_mul` overflow safety, and remaining buffer length BEFORE indexing slices or calling `Vec::with_capacity` / `vec![0u8; n]`, and local proxy listeners MUST reject non-loopback binds (`!ip.is_loopback()`) with `PermissionDenied`.
- **Reason**: Unchecked length prefixes or slice indices allow a single malformed packet to abort the daemon process or trigger remote OOM, and unguarded wildcard binds expose an open proxy on LAN/WAN.
- **Evidence**: Independent PR #6 security audit (`ctx_085855f079b3`); regression tests in `crates/flx-proto/tests/security_hardening_regression.rs` and `crates/flx-capture/tests/loopback_guard.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by negative-control regression tests in `flx-proto` and `flx-capture`

### L-008: Route every mutating RPC through `parse_actor` and `ControlPlane` — never hardcode `Actor::Human` or bypass authoritative state
- **Rule**: Every new daemon RPC handler that mutates routing or safety state (such as `scene.evaluate` and `killswitch.set`) MUST extract the caller identity via `parse_actor(p)`, enforce 2PC Dead-Man's Switch / AI guardrails inside `ControlPlane`, persist authoritative state in `Profile` with monotonic `state_version` + `AuditEntry`, and synchronize runtime handles from `ControlPlane` snapshots so reconcilers never silently overwrite settings.
- **Reason**: Hardcoding `Actor::Human` inside an RPC lets an AI actor bypass the 2PC Dead-Man's Switch, and mutating sidecar runtime flags outside `ControlPlane` skips audit logging and gets clobbered on the next `reconcile_mixed_routing`.
- **Evidence**: Independent PR #6 security audit (`ctx_085855f079b3`); regression test `regression_p1_1_and_p1_5_loopback_guard_scene_2pc_and_audited_killswitch` in `crates/flx-daemon/tests/wave2_daemon_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by regression tests in `wave2_daemon_e2e.rs`

### L-009: Never slice `&str` after raw byte `+ 1` — consume Unicode scalars via `char_indices()` / `chars()`
- **Rule**: In lexers, URI/config parsers, and escape decoders operating on `&str`, never advance by raw byte `+ 1` after a multi-byte-capable prefix (such as `\`) and then slice `&source[i..]`; always iterate with `char_indices()` or `chars()` and advance by `ch.len_utf8()`.
- **Reason**: Under `panic = "abort"`, escaping a multi-byte UTF-8 character (`"\\中"`, `"\\🚀"`) after a single-byte `+ 1` lands inside a UTF-8 sequence and aborts the process with a char-boundary panic.
- **Evidence**: Independent Wave 4 audit (`ctx_55d502289278`); fixed in `crates/flx-core/src/script/lexer.rs` with regression test `regression_p1_1_script_lexer_multibyte_utf8_escapes_never_panic` in `crates/flx-core/tests/wave4_plane_script_theme.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by multi-byte UTF-8 negative-control tests in `wave4_plane_script_theme.rs`

### L-010: Trust/taint boundaries must be fail-closed across every mutating/confirm/revoke/MCP path, and GitHub Actions expressions must pass via `env:`
- **Rule**: (1) Parse `trust`, `client_plane`, and `qos_class` fail-closed (reject any non-string JSON type or unknown enum with `InvalidArgument`, never silently falling back to `TrustedUser`), and enforce `UntrustedExternal` isolation on EVERY state-changing or confirmation RPC (`tx.confirm`, `lease.revoke`, `isolated_proxy.revoke`, `scene.evaluate` including `apply=false`, `heal.run`, `mesh.expose`, and MCP `flx_switch_mode(confirm_tx_id)` / `flx_heal` / `flx_mesh_expose`). (2) Never interpolate `${{ github.* }}` expressions directly inside GitHub Actions `run:` bash scripts; always pass them via step-level `env:` and quote `"$VAR"`.
- **Reason**: Partial taint coverage lets untrusted callers confirm pending 2PC transactions, revoke trusted leases/proxies, mutate scene state, or unlock a blocking Kill Switch via `heal.run`; silent `.and_then(Value::as_str)` fallbacks downgrade malformed `trust` payloads to `TrustedUser`; direct `${{ ... }}` interpolation enables shell injection on untrusted ref names.
- **Evidence**: Independent Wave 4 audit (`ctx_55d502289278`) & Wave 5 audit (`ctx_8fe85fb46b77`); fixed in `crates/flx-core/src/safety/taint_guards.rs`, `crates/flx-daemon/src/handlers{,_ops,_util,_wave2,_wave5}.rs`, `crates/flx-cli/src/mcp.rs`, and `.github/workflows/ci.yml`, with regression tests in `crates/flx-daemon/tests/wave4_taint_guard_regression.rs`, `crates/flx-daemon/tests/wave5_mesh_heal_intent_e2e.rs`, `crates/flx-cli/tests/mcp_taint_regression.rs`, and `crates/flx-cli/tests/mcp_wave5_e2e.rs`.
- **Seen**: 2× (2026-12-14)
- **Status**: Guarded by daemon & MCP fail-closed taint regression tests

### L-011: Canonicalize URL hosts by stripping `userinfo@`, `?`, `#`, and supporting bare/bracketed IPv6 before security pin checks
- **Rule**: All URL/target host extraction used for Anti-Self-Lockout pin checks, routing rules, or intent planning MUST share a single canonical extractor (`flx_core::extract_canonical_host`) that strips scheme, truncates at the first `/`, `?`, or `#`, strips `userinfo@` via `rsplit_once('@')`, parses `[ipv6]` brackets and bare IPv6/IPv4 literals accurately, strips trailing `.`, rejects empty/malformed hosts with `InvalidArgument`, and constructs `RuleExpr::IpCidr` when the host parses as an `IpAddr`.
- **Reason**: Naive `split('/').next()` + `split(':').next()` leaves `userinfo@` (`https://user@api.openai.com/v1`), query (`http://127.0.0.1?q=1`), fragment (`http://api.openai.com#x`), and bare IPv6 (`::1`) uncanonicalized, allowing callers to bypass Anti-Self-Lockout pins.
- **Evidence**: Independent Wave 5 audit (`ctx_8fe85fb46b77`); fixed in `crates/flx-core/src/future.rs` and `crates/flx-daemon/src/handlers_intent.rs`, with negative-control regression tests in `crates/flx-core/tests/wave5_config_and_future.rs` and `crates/flx-daemon/tests/wave5_mesh_heal_intent_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by canonical host & Anti-Self-Lockout regression tests

### L-012: Mix a per-session CSPRNG salt (or derived session key) into AEAD relay nonces — never reset counter nonces under a static key on reconnect
- **Rule**: Every AEAD session using a long-lived or network-derived symmetric key (such as `MeshRelayClient` ChaCha20-Poly1305) MUST generate a fresh CSPRNG session salt (or derive a per-connection subkey) on every connection and reject counter wraparound (`u64::MAX`) rather than resetting `seq = 1` with a deterministic static prefix.
- **Reason**: Reconnecting under the same static symmetric key with a deterministic prefix (`my_tag[..4]`) and `seq = 1` repeats the exact 96-bit ChaCha20-Poly1305 nonce across two different ciphertexts, catastrophically breaking AEAD confidentiality and Poly1305 authenticity.
- **Evidence**: Independent Wave 5 audit (`ctx_8fe85fb46b77`); fixed in `crates/flx-mesh/src/relay.rs` with reconnect salt uniqueness regression test in `crates/flx-mesh/tests/mesh_nat_relay_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by reconnect nonce-salt regression test in `mesh_nat_relay_e2e.rs`

### L-013: Domain-separate display fingerprints from wire authentication proofs and double-hash server verifiers (no Pass-the-Hash)
- **Rule**: Pairing inspection/audit/display output MUST emit a domain-separated `token_fingerprint = SHA-256("flx-pair-fingerprint:" || raw_token)` that is NEVER accepted on the wire; clients MUST authenticate via header/handshake-only `wire_auth = SHA-256("flx-relay-wire-auth:" || raw_token)` (never in URL query strings), and relays MUST immediately compute and store only `server_verifier = SHA-256("flx-relay-verifier:" || wire_auth)` in RAM.
- **Reason**: Accepting the same raw SHA-256 hash emitted by `pair inspect` or URL query logs as the relay handshake credential allows Pass-the-Hash session hijacking and preemption of active peers.
- **Evidence**: Independent Wave 7 audit (`task_476538936273`); fixed in `crates/flx-mesh/src/{pairing,relay,relay_hub}.rs` and `packaging/relay/cloudflare-worker/worker.js` with negative-control test `p1_2_pass_the_hash_fingerprint_and_server_verifier_cannot_hijack_session` in `crates/flx-mesh/tests/wave7_security_hardening_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by Pass-the-Hash regression test in `wave7_security_hardening_e2e.rs`

### L-014: Bound every relay by peer/session counts, byte budgets, handshake/body timeouts, and preempted reader cancellation
- **Rule**: Every network relay MUST enforce hard `max_active_peers`, `max_sessions` (active + dormant), per-peer `data_queue` byte caps, per-session & global `resume_cache` byte caps, handshake & frame-body read timeouts, `select!` cancellation on both `global_stop` and `peer_stop_rx` inside read loops and grace reapers, and group-verifier + per-sender quota authorization on dormant `FLXC` control caching.
- **Reason**: Frame-count-only queues allow 64 KiB frame OOM amplification; missing timeouts enable Slowloris FD exhaustion; leaving a superseded connection's read loop running lets stale sockets inject `FLXA` to wipe the new session's resume cache; unauthenticated `FLXC` caching lets unrelated peers evict dormant victims' control frames.
- **Evidence**: Independent Wave 7 audit (`task_476538936273`); fixed in `crates/flx-mesh/src/{relay_state,relay_hub}.rs` and `packaging/relay/cloudflare-worker/worker.js` with negative-control tests in `crates/flx-mesh/tests/wave7_security_hardening_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by DoS/Slowloris/eviction/takeover regression tests in `wave7_security_hardening_e2e.rs`

### L-015: Enforce AEAD recipient/reflection tag binding on decrypt and LRU-evict replay window tables
- **Rule**: Every E2E relay client decrypting AEAD frames MUST assert `dst_tag == self.my_tag` and `src_tag != self.my_tag` (both bound in AAD) to defeat reflection and cross-recipient redirection by a malicious relay, and bounded `ReplayWindowTable` maps MUST evict only the least-recently-used entry rather than `.clear()`ing all active peers' anti-replay state.
- **Reason**: When peers share a network symmetric key, omitting explicit `dst_tag`/`src_tag` checks allows a malicious relay to bounce a sender's own ciphertext back or redirect ciphertext meant for another peer; clearing the whole replay table resets replay protection for every active session simultaneously.
- **Evidence**: Independent Wave 7 audit (`task_476538936273`); fixed in `crates/flx-mesh/src/{relay,replay}.rs` with regression tests in `wave7_security_hardening_e2e.rs` and `wave7_pairing_replay_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by reflection/redirect & LRU replay regression tests

### L-016: Keep `panic = "unwind"` in root `[profile.release]` to protect `flx-ffi` `catch_unwind`; isolate lean CLI `panic = "abort"` to `[profile.release-cli]`
- **Rule**: Never set `panic = "abort"` inside `[profile.release]` in root `Cargo.toml`. Keep `panic = "unwind"` in `[profile.release]` so all `crates/flx-ffi` `extern "C"` `std::panic::catch_unwind` boundaries genuinely catch panics in Release mobile/desktop FFI builds; use the dedicated `[profile.release-cli]` (`inherits = "release"`, `panic = "abort"`) exclusively for standalone lean `flxctl` single-binary artifacts (`scripts/bench-stage1.sh`, `scripts/e2e-live-stack.sh`, `packaging/relay/Dockerfile`).
- **Reason**: Setting `panic = "abort"` on `[profile.release]` silently turns every `std::panic::catch_unwind` in `flx-ffi` into an immediate host-app `SIGABRT` crash on iOS/Android/macOS/Windows/Linux FFI consumers, defeating the FFI safety boundary.
- **Evidence**: Five-Suite RSI #05 remediation (Wave 8A); root `Cargo.toml`, `scripts/check-architecture.sh` (`tomllib` static guard + `--selftest`), `scripts/test-ffi-c-harness.sh` Release staticlib harness, `scripts/bench-stage1.sh`, `scripts/e2e-live-stack.sh`, `packaging/relay/Dockerfile`.
- **Seen**: 1× (2026-12-14)
- **Status**: Promoted -> `scripts/check-architecture.sh` (automated `tomllib` `[profile.release]` guard + `--selftest`)

### L-017: Never derive bare `serde::Deserialize` on authoritative/verified internal domain structs (RSI #06 zero-trust deserialization)
- **Rule**: Internal verified, sovereign, or decision/status domain structs (`LiquidPeerNode`, `EgressAdvertisement`, `TargetProbeMetric`, `UpstreamProxyCandidate`, `DestinationPin`, `LiquidRouteDecision`, `LiquidStatusSnapshot`, `LinkMetrics`, `LiquidEdge`, `OverlayPath`) MUST derive `Serialize` only — never bare `Deserialize`. Any untrusted external JSON ingress MUST pass through a dedicated untrusted DTO (such as `UntrustedPeerDto::into_unverified_node`) that hard-initializes `pubkey_verified = false`, `egress_truth = EgressTruth::Unreachable`, `can_reach_internet = false`, and `share_egress = ShareEgressPolicy::Off` before cryptographic or probe verification.
- **Reason**: Deriving `Deserialize` on internal structs carrying security booleans or verified truth enums (`pubkey_verified`, `actor_is_human`, `egress_truth`, `healthy`) allows any future JSON ingress boundary to accidentally forge verified peer identity, verified egress truth, or human ownership straight from untrusted wire payloads.
- **Evidence**: Independent Wave 8A audit (`task_f5579e7210bb`); fixed in `crates/flx-mesh/src/liquid_types.rs` with RSI #06 negative-control & source-guard regression tests in `crates/flx-mesh/tests/wave8_liquid_guards_e2e.rs`.
- **Seen**: 1× (2026-12-14)
- **Status**: Guarded by RSI #06 negative-control & static source-assertion tests in `wave8_liquid_guards_e2e.rs`
