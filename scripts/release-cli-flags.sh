#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Emit lossless size-optimization RUSTFLAGS for standalone `[profile.release-cli]` builds only.
# Never applied to `[profile.release]` so `flx-ffi` `panic = "unwind"` / `catch_unwind` (RSI #05) stays intact.

set -euo pipefail

REPO_ROOT="$(cd "${1:-$(dirname "${BASH_SOURCE[0]}")/..}" && pwd)"
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"

FLAGS=(
    "--remap-path-prefix=${CARGO_HOME_DIR}/registry/src/=c/"
    "--remap-path-prefix=${RUSTUP_HOME_DIR}/toolchains/=r/"
    "--remap-path-prefix=${REPO_ROOT}=p"
    "-C" "force-unwind-tables=no"
    "-C" "llvm-args=-enable-machine-outliner=always"
    "-C" "llvm-args=-machine-outliner-reruns=5"
    "-C" "llvm-args=-enable-merge-functions"
    "-C" "llvm-args=-mergefunc-use-aliases"
)

if [[ "$(uname -s)" == "Darwin" ]]; then
    FLAGS+=(
        "-C" "link-arg=-Wl,-dead_strip"
        "-C" "link-arg=-Wl,-no_function_starts"
        "-C" "link-arg=-Wl,-no_data_in_code_info"
    )
elif [[ "$(uname -s)" == "Linux" ]]; then
    FLAGS+=(
        "-C" "link-arg=-Wl,--gc-sections"
        "-C" "link-arg=-Wl,--as-needed"
    )
fi

printf '%s\n' "${FLAGS[*]}"
