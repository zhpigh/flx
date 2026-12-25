#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Portable HarmonyOS NEXT (.hap) build script for flx (Phone / Tablet / PC 2in1).
# Resolves HarmonyOS Command Line Tools from OHOS_CLT_HOME / DEVECO_SDK_HOME
# with portable $HOME fallback (zero hardcoded personal paths).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OHOS_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${OHOS_DIR}/../.." && pwd)"

BUILD_MODE="${FLX_OHOS_BUILD_MODE:-release}"
PRODUCT="${FLX_OHOS_PRODUCT:-default}"
TARGET_TRIPLE="aarch64-unknown-linux-ohos"
OUT_HAP_COPY="${FLX_OHOS_OUT_HAP:-}"

resolve_clt_home() {
  if [[ -n "${OHOS_CLT_HOME:-}" && -d "${OHOS_CLT_HOME}" ]]; then
    echo "${OHOS_CLT_HOME}"
    return 0
  fi
  if [[ -n "${DEVECO_SDK_HOME:-}" && -d "${DEVECO_SDK_HOME}/.." ]]; then
    local parent
    parent="$(cd "${DEVECO_SDK_HOME}/.." && pwd)"
    if [[ -x "${parent}/bin/hvigorw" ]]; then
      echo "${parent}"
      return 0
    fi
  fi
  local candidate
  for candidate in \
    "${HOME}/Library/Huawei/command-line-tools/command-line-tools" \
    "${HOME}/Library/Huawei/command-line-tools" \
    "${HOME}/Huawei/command-line-tools/command-line-tools" \
    "${HOME}/command-line-tools"; do
    if [[ -x "${candidate}/bin/hvigorw" ]]; then
      echo "${candidate}"
      return 0
    fi
  done
  return 1
}

CLT_HOME="$(resolve_clt_home || true)"
if [[ -z "${CLT_HOME}" ]]; then
  echo "ERROR: HarmonyOS Command Line Tools not found." >&2
  echo "Set OHOS_CLT_HOME or DEVECO_SDK_HOME to your HarmonyOS command-line-tools installation." >&2
  exit 1
fi

SDK_HOME="${DEVECO_SDK_HOME:-${CLT_HOME}/sdk}"
LLVM_BIN="${SDK_HOME}/default/openharmony/native/llvm/bin"
OHOS_CLANG="${LLVM_BIN}/${TARGET_TRIPLE}-clang"
OHOS_CLANGXX="${LLVM_BIN}/${TARGET_TRIPLE}-clang++"
LLVM_AR="${LLVM_BIN}/llvm-ar"
LLVM_RANLIB="${LLVM_BIN}/llvm-ranlib"
LLVM_READELF="${LLVM_BIN}/llvm-readelf"

if [[ ! -x "${OHOS_CLANG}" ]]; then
  echo "ERROR: Missing OHOS native clang at ${OHOS_CLANG}" >&2
  exit 1
fi

export DEVECO_SDK_HOME="${SDK_HOME}"
export PATH="${CLT_HOME}/bin:${CLT_HOME}/tool/node/bin:${PATH}"

if ! rustup target list --installed | grep -qx "${TARGET_TRIPLE}"; then
  echo "==> Installing Rust target ${TARGET_TRIPLE}..."
  rustup target add "${TARGET_TRIPLE}"
fi

echo "==> Cross-compiling flx-ffi (${TARGET_TRIPLE}, release) with DT_SONAME=libflx_ffi.so..."
(
  cd "${REPO_ROOT}"
  CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" \
  CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER="${OHOS_CLANG}" \
  CC_aarch64_unknown_linux_ohos="${OHOS_CLANG}" \
  CXX_aarch64_unknown_linux_ohos="${OHOS_CLANGXX}" \
  AR_aarch64_unknown_linux_ohos="${LLVM_AR}" \
  RANLIB_aarch64_unknown_linux_ohos="${LLVM_RANLIB}" \
  cargo rustc --release --target "${TARGET_TRIPLE}" -p flx-ffi --lib -- \
    -C link-arg=-Wl,-soname,libflx_ffi.so
)

RUST_SO="${REPO_ROOT}/target/${TARGET_TRIPLE}/release/libflx_ffi.so"
BUNDLE_DIR="${OHOS_DIR}/entry/libs/arm64-v8a"
mkdir -p "${BUNDLE_DIR}"
cp "${RUST_SO}" "${BUNDLE_DIR}/libflx_ffi.so"

echo "==> Installing ohpm dependencies & building HarmonyOS .hap (${BUILD_MODE})..."
(
  cd "${OHOS_DIR}"
  ohpm install --all --registry https://ohpm.openharmony.cn/ohpm/ --strict_ssl true
  rm -rf "${OHOS_DIR}/entry/.cxx"
  hvigorw clean --no-daemon
  hvigorw assembleHap --mode module -p "product=${PRODUCT}" -p "buildMode=${BUILD_MODE}" --no-daemon
)

HAP_PATH="${OHOS_DIR}/entry/build/${PRODUCT}/outputs/${PRODUCT}/entry-${PRODUCT}-unsigned.hap"
if [[ ! -f "${HAP_PATH}" ]]; then
  HAP_PATH="$(find "${OHOS_DIR}/entry/build" -name "*.hap" | head -n 1 || true)"
fi
if [[ -z "${HAP_PATH}" || ! -f "${HAP_PATH}" ]]; then
  echo "ERROR: Expected .hap output not found under ${OHOS_DIR}/entry/build" >&2
  exit 1
fi

echo "==> Verifying .hap archive contents and ELF DT_NEEDED..."
ZIP_LISTING="$(unzip -l "${HAP_PATH}")"
echo "${ZIP_LISTING}"
echo "${ZIP_LISTING}" | grep -q "libs/arm64-v8a/libflx_ffi.so"
echo "${ZIP_LISTING}" | grep -q "libs/arm64-v8a/libflx_ohos_napi.so"
echo "${ZIP_LISTING}" | grep -q "ets/modules.abc"

NAPI_SO="${OHOS_DIR}/entry/build/${PRODUCT}/intermediates/libs/${PRODUCT}/arm64-v8a/libflx_ohos_napi.so"
if [[ -x "${LLVM_READELF}" && -f "${NAPI_SO}" ]]; then
  NEEDED_LINES="$("${LLVM_READELF}" -d "${NAPI_SO}" | grep -E 'NEEDED|SONAME' || true)"
  echo "${NEEDED_LINES}"
  if echo "${NEEDED_LINES}" | grep -q "/"; then
    echo "ERROR: libflx_ohos_napi.so DT_NEEDED contains an absolute host path!" >&2
    exit 1
  fi
fi

if [[ -n "${OUT_HAP_COPY}" ]]; then
  mkdir -p "$(dirname "${OUT_HAP_COPY}")"
  cp "${HAP_PATH}" "${OUT_HAP_COPY}"
  echo "==> Copied .hap to ${OUT_HAP_COPY}"
fi

echo "PASS: Built verified HarmonyOS NEXT .hap at ${HAP_PATH}"
