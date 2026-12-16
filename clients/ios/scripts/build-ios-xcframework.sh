#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Builds `FlxCore.xcframework` from Rust `crates/flx-ffi` static libraries + `packaging/ffi/flx_core.h`
# for iOS device (`aarch64-apple-ios`) and iOS simulator (`aarch64-apple-ios-sim`).
#
# Usage:
#   bash clients/ios/scripts/build-ios-xcframework.sh --check-only
#   bash clients/ios/scripts/build-ios-xcframework.sh [--verify-swift]

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
IOS_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${IOS_DIR}/../.." && pwd)"
HEADER_PATH="${REPO_ROOT}/packaging/ffi/flx_core.h"
UMBRELLA_HEADER="${IOS_DIR}/Sources/CFlxCore/flx_core_umbrella.h"
MODULEMAP_PATH="${IOS_DIR}/Sources/CFlxCore/module.modulemap"
FFI_CARGO_TOML="${REPO_ROOT}/crates/flx-ffi/Cargo.toml"
TUNNEL_PROVIDER="${IOS_DIR}/Sources/FlxIosPacketTunnel/FlxPacketTunnelProvider.swift"
TUNNEL_MODELS="${IOS_DIR}/Sources/FlxIosModels/FlxTunnelPlanModels.swift"
DIST_DIR="${IOS_DIR}/dist"
STAGE_DIR="${IOS_DIR}/.xcframework-stage"
OUT_XCFRAMEWORK="${DIST_DIR}/FlxCore.xcframework"

CHECK_ONLY=0
VERIFY_SWIFT=0

for arg in "$@"; do
  case "${arg}" in
    --check-only) CHECK_ONLY=1 ;;
    --verify-swift) VERIFY_SWIFT=1 ;;
    -h|--help)
      echo "Usage: $0 [--check-only] [--verify-swift]"
      exit 0
      ;;
    *)
      echo "ERROR: Unknown argument '${arg}'" >&2
      exit 2
      ;;
  esac
done

REQUIRED_SYMBOLS=(
  "flx_abi_version"
  "flx_engine_create"
  "flx_engine_destroy"
  "flx_tunnel_set_protect_callback"
  "flx_tunnel_start_with_fd"
  "flx_tunnel_stop"
  "flx_engine_handle_rpc"
  "flx_string_free"
  "flx_json_buffer_free"
)

verify_ffi_contract() {
  echo "==> [1/4] Verify C11 FFI header contract (${HEADER_PATH})"
  for f in "${HEADER_PATH}" "${UMBRELLA_HEADER}" "${MODULEMAP_PATH}" "${FFI_CARGO_TOML}" "${TUNNEL_PROVIDER}" "${TUNNEL_MODELS}"; do
    if [[ ! -f "${f}" ]]; then
      echo "FAIL: Missing required file ${f}" >&2
      exit 1
    fi
  done

  if ! grep -q "SPDX-License-Identifier: Apache-2.0" "${HEADER_PATH}"; then
    echo "FAIL: flx_core.h missing Apache-2.0 SPDX header" >&2
    exit 1
  fi
  if ! grep -q "typedef intptr_t flx_tun_handle_t;" "${HEADER_PATH}"; then
    echo "FAIL: flx_core.h missing pointer-safe flx_tun_handle_t" >&2
    exit 1
  fi
  for sym in "${REQUIRED_SYMBOLS[@]}"; do
    if ! grep -qE "FLX_API[[:space:]].*\b${sym}\(" "${HEADER_PATH}"; then
      echo "FAIL: Missing FLX_API symbol '${sym}' in flx_core.h" >&2
      exit 1
    fi
  done

  if ! grep -q "staticlib" "${FFI_CARGO_TOML}"; then
    echo "FAIL: crates/flx-ffi/Cargo.toml must declare staticlib crate-type" >&2
    exit 1
  fi

  if command -v clang >/dev/null 2>&1; then
    clang -std=c11 -Wall -Wextra -Werror -fsyntax-only -x c "${UMBRELLA_HEADER}"
    echo "PASS clang C11 syntax check on CFlxCore umbrella header"
  fi
}

verify_tunnel_redlines() {
  echo "==> [2/4] Verify iOS NEPacketTunnelProvider (<15 MB guard, 100.64.0.0/10, .flx MagicDNS)"
  if ! grep -q "hardLimitBytes: UInt64 = 15 \* 1024 \* 1024" "${TUNNEL_MODELS}"; then
    echo "FAIL: Missing 15 MB hardLimitBytes in ${TUNNEL_MODELS}" >&2
    exit 1
  fi
  if ! grep -q 'cgnatCidr = "100.64.0.0/10"' "${TUNNEL_MODELS}"; then
    echo "FAIL: Missing 100.64.0.0/10 CGNAT plan in ${TUNNEL_MODELS}" >&2
    exit 1
  fi
  if ! grep -q 'defaultMagicDnsServer = "100.100.100.100"' "${TUNNEL_MODELS}"; then
    echo "FAIL: Missing 100.100.100.100 MagicDNS server in ${TUNNEL_MODELS}" >&2
    exit 1
  fi
  if ! grep -q "class FlxPacketTunnelProvider: NEPacketTunnelProvider" "${TUNNEL_PROVIDER}"; then
    echo "FAIL: Missing FlxPacketTunnelProvider subclass in ${TUNNEL_PROVIDER}" >&2
    exit 1
  fi
  if grep -q '@_silgen_name("flx_' "${TUNNEL_PROVIDER}"; then
    echo "FAIL: Forbidden @_silgen_name FFI bypass in ${TUNNEL_PROVIDER}" >&2
    exit 1
  fi
  echo "PASS iOS tunnel redline checks (<15 MB guard, 100.64.0.0/10, .flx MagicDNS, CFlxCore ABI)"
}

verify_toolchain() {
  echo "==> [3/4] Verify Rust iOS targets & Xcode SDK availability"
  local installed_targets=""
  if command -v rustup >/dev/null 2>&1; then
    installed_targets="$(rustup target list --installed)"
  fi
  for tgt in aarch64-apple-ios aarch64-apple-ios-sim; do
    if ! grep -qx "${tgt}" <<< "${installed_targets}"; then
      echo "WARN: Rust target '${tgt}' is not installed (install via: rustup target add ${tgt})" >&2
      if [[ "${CHECK_ONLY}" -eq 0 ]]; then
        exit 1
      fi
    fi
  done
  if ! command -v xcodebuild >/dev/null 2>&1; then
    echo "FAIL: xcodebuild not found" >&2
    exit 1
  fi
  xcodebuild -showsdks | grep -q "iphonesimulator" || {
    echo "FAIL: iphonesimulator SDK not installed" >&2
    exit 1
  }
  echo "PASS toolchain check (rustup iOS targets + xcodebuild + iphonesimulator SDK)"
}

run_swift_verification() {
  echo "==> [Swift Verify] swift test + iphonesimulator compilation"
  (
    cd "${IOS_DIR}"
    swift test
    local sim_sdk
    sim_sdk="$(xcrun --sdk iphonesimulator --show-sdk-path)"
    swift build \
      --triple arm64-apple-ios17.0-simulator \
      --sdk "${sim_sdk}" \
      --target FlxIosPacketTunnel
  )
}

build_xcframework() {
  echo "==> [4/4] Cross-compile flx-ffi staticlib & package FlxCore.xcframework"
  export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
  (
    cd "${REPO_ROOT}"
    cargo build --release -p flx-ffi --target aarch64-apple-ios
    cargo build --release -p flx-ffi --target aarch64-apple-ios-sim
  )

  rm -rf "${STAGE_DIR}" "${OUT_XCFRAMEWORK}"
  mkdir -p "${STAGE_DIR}/headers" "${DIST_DIR}"
  cp "${HEADER_PATH}" "${STAGE_DIR}/headers/flx_core.h"
  cat > "${STAGE_DIR}/headers/module.modulemap" <<'EOF'
module CFlxCore {
    header "flx_core.h"
    export *
}
EOF

  local ios_lib="${REPO_ROOT}/target/aarch64-apple-ios/release/libflx_ffi.a"
  local sim_lib="${REPO_ROOT}/target/aarch64-apple-ios-sim/release/libflx_ffi.a"
  if [[ ! -f "${ios_lib}" || ! -f "${sim_lib}" ]]; then
    echo "FAIL: Expected static libraries missing (${ios_lib}, ${sim_lib})" >&2
    exit 1
  fi

  xcodebuild -create-xcframework \
    -library "${ios_lib}" -headers "${STAGE_DIR}/headers" \
    -library "${sim_lib}" -headers "${STAGE_DIR}/headers" \
    -output "${OUT_XCFRAMEWORK}"

  rm -rf "${STAGE_DIR}"
  if [[ ! -f "${OUT_XCFRAMEWORK}/Info.plist" ]]; then
    echo "FAIL: FlxCore.xcframework missing Info.plist" >&2
    exit 1
  fi
  echo "PASS built ${OUT_XCFRAMEWORK} (ios-arm64 + ios-arm64-simulator)"
}

verify_ffi_contract
verify_tunnel_redlines
verify_toolchain

if [[ "${CHECK_ONLY}" -eq 1 ]]; then
  echo "==> [4/4] --check-only dry-run complete (0 artifacts left behind)"
  echo "PASS build-ios-xcframework.sh --check-only (${#REQUIRED_SYMBOLS[@]} FFI symbols, C11 header, <15 MB tunnel guard, iOS SDK OK)"
  exit 0
fi

build_xcframework
if [[ "${VERIFY_SWIFT}" -eq 1 ]]; then
  run_swift_verification
fi
