#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Zero-Gradle native Android APK builder & verifier for flx (`dev.flx.android`).
# Uses Android SDK aapt2 + javac + d8 + zipalign + apksigner directly, and bundles
# real `arm64-v8a` native Rust core (`libflx_ffi.so`) + C11 JNI bridge (`libflx_jni.so`)
# whenever Android NDK and the `aarch64-linux-android` Rust target are available.

set -euo pipefail

REQUIRE_NATIVE=0
SHELL_ONLY=0
for arg in "$@"; do
  case "$arg" in
    --require-native) REQUIRE_NATIVE=1 ;;
    --shell-only) SHELL_ONLY=1 ;;
    *) echo "Unknown flag: $arg" >&2; exit 2 ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ANDROID_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
REPO_ROOT="$(cd "${ANDROID_DIR}/../.." && pwd)"
APP_MAIN="${ANDROID_DIR}/app/src/main"
BUILD_DIR="${ANDROID_DIR}/build"
DIST_DIR="${ANDROID_DIR}/dist"
OUT_APK="${DIST_DIR}/flx-android.apk"
MAX_APK_BYTES=2097152
MAX_NATIVE_APK_BYTES=12582912

SDK_ROOT="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-${HOME}/Library/Android/sdk}}"
if [[ ! -d "${SDK_ROOT}" ]]; then
  echo "ERROR: Android SDK not found at ${SDK_ROOT}" >&2
  exit 1
fi

BUILD_TOOLS_DIR="$(ls -1d "${SDK_ROOT}"/build-tools/* 2>/dev/null | sort -V | tail -n 1)"
PLATFORM_DIR="$(ls -1d "${SDK_ROOT}"/platforms/android-* 2>/dev/null | sort -V | tail -n 1)"
ANDROID_JAR="${PLATFORM_DIR}/android.jar"

for tool in aapt2 d8 zipalign apksigner; do
  if [[ ! -x "${BUILD_TOOLS_DIR}/${tool}" ]]; then
    echo "ERROR: Missing SDK tool ${BUILD_TOOLS_DIR}/${tool}" >&2
    exit 1
  fi
done
if [[ ! -f "${ANDROID_JAR}" ]]; then
  echo "ERROR: Missing android.jar at ${ANDROID_JAR}" >&2
  exit 1
fi

locate_ndk_bin() {
  local candidates=()
  [[ -n "${ANDROID_NDK_HOME:-}" ]] && candidates+=("${ANDROID_NDK_HOME}")
  [[ -n "${ANDROID_NDK_ROOT:-}" ]] && candidates+=("${ANDROID_NDK_ROOT}")
  [[ -n "${ANDROID_NDK_LATEST_HOME:-}" ]] && candidates+=("${ANDROID_NDK_LATEST_HOME}")
  candidates+=("/opt/homebrew/share/android-ndk")
  if [[ -d "${SDK_ROOT}/ndk" ]]; then
    while IFS= read -r d; do
      candidates+=("$d")
    done < <(ls -1d "${SDK_ROOT}"/ndk/* 2>/dev/null | sort -Vr)
  fi
  for ndk in "${candidates[@]}"; do
    if [[ -d "${ndk}/toolchains/llvm/prebuilt" ]]; then
      local prebuilt
      prebuilt="$(ls -1d "${ndk}"/toolchains/llvm/prebuilt/* 2>/dev/null | head -n 1)"
      if [[ -x "${prebuilt}/bin/aarch64-linux-android26-clang" ]]; then
        echo "${prebuilt}/bin"
        return 0
      fi
    fi
  done
  return 1
}

echo "==> SDK: ${SDK_ROOT}"
echo "==> Build-tools: ${BUILD_TOOLS_DIR}"
echo "==> Platform: ${ANDROID_JAR}"

rm -rf "${BUILD_DIR}"
mkdir -p "${BUILD_DIR}/gen" "${BUILD_DIR}/classes" "${BUILD_DIR}/dex" "${BUILD_DIR}/jni/lib/arm64-v8a" "${DIST_DIR}"

echo "==> [1/7] aapt2 compile resources & verify lowercase flx app_name"
python3 - "${APP_MAIN}/res" <<'PY'
import pathlib, sys, xml.etree.ElementTree as ET
for sp in sorted(pathlib.Path(sys.argv[1]).glob("values*/strings.xml")):
    vals = [e.text for e in ET.parse(sp).getroot().findall("string") if e.attrib.get("name") == "app_name"]
    if vals != ["flx"]:
        raise SystemExit(f"FAIL: {sp} app_name={vals!r} must be ['flx']")
PY
"${BUILD_TOOLS_DIR}/aapt2" compile \
  --dir "${APP_MAIN}/res" \
  -o "${BUILD_DIR}/res.zip"

echo "==> [2/7] aapt2 link manifest & generate R.java"
"${BUILD_TOOLS_DIR}/aapt2" link \
  -I "${ANDROID_JAR}" \
  --manifest "${APP_MAIN}/AndroidManifest.xml" \
  --java "${BUILD_DIR}/gen" \
  --min-sdk-version 26 \
  --target-sdk-version 35 \
  --version-code 5 \
  --version-name "1.0.1" \
  -o "${BUILD_DIR}/unaligned.apk" \
  "${BUILD_DIR}/res.zip"

echo "==> [3/7] javac compile pure-Java Android sources"
JAVA_SOURCES=()
while IFS= read -r f; do
  JAVA_SOURCES+=("$f")
done < <(find "${APP_MAIN}/java" "${BUILD_DIR}/gen" -name '*.java' | sort)

javac -source 11 -target 11 -encoding UTF-8 \
  -classpath "${ANDROID_JAR}" \
  -d "${BUILD_DIR}/classes" \
  "${JAVA_SOURCES[@]}"

echo "==> [4/7] JVM unit checks (BLAKE3 + PairingCodec + Routing + MagicDNS + FXT1 + Wave30/31/38/88C)"
javac -source 11 -target 11 -encoding UTF-8 \
  -classpath "${ANDROID_JAR}:${BUILD_DIR}/classes" \
  -d "${BUILD_DIR}" \
  "${SCRIPT_DIR}/JvmSelfTest.java" "${SCRIPT_DIR}/Wave3031JvmTest.java"
java -cp "${BUILD_DIR}:${BUILD_DIR}/classes:${ANDROID_JAR}" JvmSelfTest
java -cp "${BUILD_DIR}:${BUILD_DIR}/classes:${ANDROID_JAR}" Wave3031JvmTest

echo "==> [5/7] Build & bundle arm64-v8a native core (libflx_ffi.so + libflx_jni.so)"
NATIVE_BUNDLED=0
NDK_BIN=""
if [[ "${SHELL_ONLY}" -eq 0 ]]; then
  if [[ -n "${FLX_PREBUILT_ANDROID_LIBS_DIR:-}" ]] \
    && [[ -f "${FLX_PREBUILT_ANDROID_LIBS_DIR}/libflx_ffi.so" ]] \
    && [[ -f "${FLX_PREBUILT_ANDROID_LIBS_DIR}/libflx_jni.so" ]]; then
    echo "    Reusing prebuilt arm64-v8a native libs from ${FLX_PREBUILT_ANDROID_LIBS_DIR}"
    cp "${FLX_PREBUILT_ANDROID_LIBS_DIR}/libflx_ffi.so" "${BUILD_DIR}/jni/lib/arm64-v8a/libflx_ffi.so"
    cp "${FLX_PREBUILT_ANDROID_LIBS_DIR}/libflx_jni.so" "${BUILD_DIR}/jni/lib/arm64-v8a/libflx_jni.so"
    (cd "${BUILD_DIR}/jni" && zip -q -r -u "${BUILD_DIR}/unaligned.apk" lib/)
    NATIVE_BUNDLED=1
  elif NDK_BIN="$(locate_ndk_bin 2>/dev/null)" && rustup target list --installed 2>/dev/null | grep -qx "aarch64-linux-android"; then
    echo "    NDK bin: ${NDK_BIN}"
    CLANG_AARCH64="${NDK_BIN}/aarch64-linux-android26-clang"
    LLVM_AR="${NDK_BIN}/llvm-ar"
    LLVM_STRIP="${NDK_BIN}/llvm-strip"
    FFI_SO="${REPO_ROOT}/target/aarch64-linux-android/release/libflx_ffi.so"

    (
      cd "${REPO_ROOT}"
      CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}" \
      CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="${CLANG_AARCH64}" \
      CC_aarch64_linux_android="${CLANG_AARCH64}" \
      AR_aarch64_linux_android="${LLVM_AR}" \
      CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-soname,libflx_ffi.so -C link-arg=-Wl,-z,max-page-size=16384" \
      cargo build --release --target aarch64-linux-android -p flx-ffi
    )

    cp "${FFI_SO}" "${BUILD_DIR}/jni/lib/arm64-v8a/libflx_ffi.so"
    "${CLANG_AARCH64}" -std=c11 -Wall -Wextra -Werror -O2 -shared -fPIC \
      -Wl,-soname,libflx_jni.so -Wl,-z,max-page-size=16384 \
      -I"${REPO_ROOT}/packaging/ffi" \
      "${APP_MAIN}/cpp/flx_jni.c" \
      -L"${BUILD_DIR}/jni/lib/arm64-v8a" -lflx_ffi -llog \
      -o "${BUILD_DIR}/jni/lib/arm64-v8a/libflx_jni.so"
    if [[ -x "${LLVM_STRIP}" ]]; then
      "${LLVM_STRIP}" --strip-unneeded "${BUILD_DIR}/jni/lib/arm64-v8a/libflx_jni.so"
    fi
    (cd "${BUILD_DIR}/jni" && zip -q -r -u "${BUILD_DIR}/unaligned.apk" lib/)
    NATIVE_BUNDLED=1
  elif [[ "${REQUIRE_NATIVE}" -eq 1 ]]; then
    echo "ERROR: --require-native set but Android NDK or rustup target aarch64-linux-android is missing" >&2
    exit 1
  else
    echo "    WARN: Android NDK or rustup aarch64-linux-android not found; building pure-Java shell APK"
  fi
fi

echo "==> [6/7] d8 dex compilation + zipalign"
CLASS_FILES=()
while IFS= read -r f; do
  CLASS_FILES+=("$f")
done < <(find "${BUILD_DIR}/classes" -name '*.class' | sort)

"${BUILD_TOOLS_DIR}/d8" \
  --release \
  --min-api 26 \
  --lib "${ANDROID_JAR}" \
  --output "${BUILD_DIR}/dex" \
  "${CLASS_FILES[@]}"

(cd "${BUILD_DIR}/dex" && zip -q -u "${BUILD_DIR}/unaligned.apk" classes*.dex)
"${BUILD_TOOLS_DIR}/zipalign" -f -p 4 "${BUILD_DIR}/unaligned.apk" "${BUILD_DIR}/aligned.apk"

echo "==> [7/7] apksigner sign & verify"
KEYSTORE="${FLX_ANDROID_KEYSTORE:-${HOME}/.android/flx-debug.keystore}"
mkdir -p "$(dirname "${KEYSTORE}")"
if [[ ! -f "${KEYSTORE}" ]]; then
  echo "    Generating persistent local Android debug keystore at ${KEYSTORE}"
  keytool -genkeypair -noprompt \
    -keystore "${KEYSTORE}" \
    -storepass android \
    -keypass android \
    -alias flxdebug \
    -keyalg RSA \
    -keysize 2048 \
    -validity 10000 \
    -dname "CN=flx, OU=Android, O=flx, L=Local, S=Local, C=US" >/dev/null 2>&1
else
  echo "    Reusing persistent Android debug keystore at ${KEYSTORE}"
fi

"${BUILD_TOOLS_DIR}/apksigner" sign \
  --ks "${KEYSTORE}" \
  --ks-pass pass:android \
  --key-pass pass:android \
  --ks-key-alias flxdebug \
  --out "${OUT_APK}" \
  "${BUILD_DIR}/aligned.apk"

"${BUILD_TOOLS_DIR}/apksigner" verify --verbose "${OUT_APK}"

if [[ "${NATIVE_BUNDLED}" -eq 1 ]]; then
  APK_ENTRIES="$(unzip -Z1 "${OUT_APK}")"
  grep -Fxq "lib/arm64-v8a/libflx_ffi.so" <<< "${APK_ENTRIES}" || { echo "FAIL: missing libflx_ffi.so in APK" >&2; exit 1; }
  grep -Fxq "lib/arm64-v8a/libflx_jni.so" <<< "${APK_ENTRIES}" || { echo "FAIL: missing libflx_jni.so in APK" >&2; exit 1; }
  LIMIT_BYTES="${MAX_NATIVE_APK_BYTES}"
else
  LIMIT_BYTES="${MAX_APK_BYTES}"
fi

APK_BYTES="$(stat -f%z "${OUT_APK}" 2>/dev/null || stat -c%s "${OUT_APK}")"
if (( APK_BYTES > LIMIT_BYTES )); then
  echo "FAIL: APK size ${APK_BYTES} bytes exceeds limit ${LIMIT_BYTES} bytes" >&2
  exit 1
fi

rm -rf "${BUILD_DIR}"
echo "PASS flx Android APK built & verified: ${OUT_APK} (${APK_BYTES} bytes <= ${LIMIT_BYTES}, native_bundled=${NATIVE_BUNDLED})"
