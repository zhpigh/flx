set shell := ["bash", "-euo", "pipefail", "-c"]

export CARGO_BUILD_JOBS := env_var_or_default("CARGO_BUILD_JOBS", "2")
export RUST_TEST_THREADS := env_var_or_default("RUST_TEST_THREADS", "2")

# Default recipe: run the single completion gate
default: check

# Seconds-level fast static & cross-platform hygiene gate
check-fast: fmt-check check-licenses check-arch check-locales check-platform-shells
    @echo "✅ All flx fast RSI gates passed."

# Single completion gate: must pass 100% before any commit or PR
check: fmt-check clippy test check-licenses check-arch check-i18n check-locales check-platform-shells check-ffi
    @echo "✅ All flx full-stack RSI gates passed."

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

check-licenses:
    @if command -v cargo-deny >/dev/null 2>&1; then \
        echo "→ Running cargo deny check licenses..."; \
        cargo deny check licenses; \
    else \
        echo "→ cargo-deny not installed locally; relying on zero-dep scripts/check-licenses.py"; \
    fi
    python3 scripts/check-licenses.py --selftest
    python3 scripts/check-licenses.py

check-arch:
    bash scripts/check-architecture.sh --selftest
    bash scripts/check-architecture.sh

check-i18n:
    cargo test -p flx-i18n -- --nocapture

check-locales:
    python3 scripts/sync-locales.py --check
    python3 scripts/verify-i18n-leaks.py --check --selftest

check-platform-shells:
    python3 packaging/scripts/verify-platform-shells.py --check --selftest

check-ffi:
    bash scripts/test-ffi-c-harness.sh

bench:
    bash scripts/bench-stage1.sh

e2e-live:
    bash scripts/e2e-live-stack.sh

build-release:
    RUSTFLAGS="$(bash scripts/release-cli-flags.sh)" cargo build --profile release-cli -p flx-cli --bin flxctl
