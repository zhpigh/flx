#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Zero-Gradle native Android TV (Leanback) APK builder & verifier (`dev.flx.tv`).
# Uses Android SDK aapt2 + javac + d8 + zipalign + apksigner directly (size <= 1.0 MB).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TV_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
APP_MAIN="${TV_DIR}/android-tv"
BUILD_DIR="${TV_DIR}/build-android-tv"
DIST_DIR="${TV_DIR}/dist"
OUT_APK="${DIST_DIR}/flx-android-tv.apk"
MAX_APK_BYTES=1048576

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

rm -rf "${BUILD_DIR}"
mkdir -p "${BUILD_DIR}/gen" "${BUILD_DIR}/classes" "${BUILD_DIR}/dex" "${DIST_DIR}"

echo "==> [1/6] aapt2 compile Android TV resources"
"${BUILD_TOOLS_DIR}/aapt2" compile \
  --dir "${APP_MAIN}/res" \
  -o "${BUILD_DIR}/res.zip"

echo "==> [2/6] aapt2 link Leanback manifest & generate R.java"
"${BUILD_TOOLS_DIR}/aapt2" link \
  -I "${ANDROID_JAR}" \
  --manifest "${APP_MAIN}/AndroidManifest.xml" \
  --java "${BUILD_DIR}/gen" \
  --min-sdk-version 26 \
  --target-sdk-version 35 \
  --version-code 1 \
  --version-name "0.1.0" \
  -o "${BUILD_DIR}/unaligned.apk" \
  "${BUILD_DIR}/res.zip"

echo "==> [3/6] javac compile Leanback Android TV Java sources"
JAVA_SOURCES=()
while IFS= read -r f; do
  JAVA_SOURCES+=("$f")
done < <(find "${APP_MAIN}/java" "${BUILD_DIR}/gen" -name '*.java' | sort)

javac -source 11 -target 11 -encoding UTF-8 \
  -classpath "${ANDROID_JAR}" \
  -d "${BUILD_DIR}/classes" \
  "${JAVA_SOURCES[@]}"

echo "==> [4/6] JVM self-test (D-Pad navigation + Rule|Global + Permanent 1-Device-1-Code + FFI fallback)"
cat > "${BUILD_DIR}/TvJvmSelfTest.java" <<'EOF'
import dev.flx.tv.FlxTvState;

public final class TvJvmSelfTest {
    public static void main(String[] args) {
        FlxTvState st = new FlxTvState();
        if (!FlxTvState.MODE_RULE.equals(st.getMode()) || st.isConnected()) {
            throw new AssertionError("Initial TV state mismatch");
        }
        // D-Pad center toggles tunnel power
        st.activateFocusedSlot();
        if (!st.isConnected()) {
            throw new AssertionError("D-Pad center power toggle failed");
        }
        // D-Pad down -> MODE_RULE -> right -> MODE_GLOBAL -> center
        st.moveFocusDown();
        st.moveFocusRight();
        if (st.getFocusedSlot() != FlxTvState.FocusSlot.MODE_GLOBAL) {
            throw new AssertionError("D-Pad right to MODE_GLOBAL failed");
        }
        st.activateFocusedSlot();
        if (!FlxTvState.MODE_GLOBAL.equals(st.getMode())) {
            throw new AssertionError("Global mode switch failed");
        }
        st.moveFocusLeft();
        st.activateFocusedSlot();
        if (!FlxTvState.MODE_RULE.equals(st.getMode())) {
            throw new AssertionError("Rule mode switch failed");
        }
        // Permanent 1-device-1-code pairing
        String oldCode = st.getPermanentShortCode();
        if (!oldCode.contains("-") || !st.isPermanentPairing() || st.getPairingTtlSecs() != 0) {
            throw new AssertionError("Permanent pairing contract failed");
        }
        String newCode = st.regeneratePermanentCode();
        if (newCode.equals(oldCode) || !st.getPermanentPairUri().contains("permanent=1")) {
            throw new AssertionError("Permanent code regeneration failed");
        }
        // Fastest exit selection & FFI graceful fallback
        if (st.resolveFastestExit() == null || !"SG-Marina-01".equals(st.resolveFastestExit().name)) {
            throw new AssertionError("Fastest exit resolution failed");
        }
        if (!FlxTvState.BACKEND_BUILTIN.equals(st.getRuntimeBackend())) {
            throw new AssertionError("Expected builtin_light_core fallback");
        }
        System.out.println("PASS Android TV JVM self-test: D-Pad + Rule|Global + PermanentCode + FFI fallback OK");
    }
}
EOF
javac -source 11 -target 11 -encoding UTF-8 -classpath "${ANDROID_JAR}:${BUILD_DIR}/classes" -d "${BUILD_DIR}" "${BUILD_DIR}/TvJvmSelfTest.java"
java -cp "${BUILD_DIR}:${BUILD_DIR}/classes:${ANDROID_JAR}" TvJvmSelfTest

echo "==> [5/6] d8 dex compilation + zipalign"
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

echo "==> [6/6] apksigner sign & verify (v2+v3)"
KEYSTORE="${BUILD_DIR}/flx-tv-debug.keystore"
keytool -genkeypair -noprompt \
  -keystore "${KEYSTORE}" \
  -storepass android \
  -keypass android \
  -alias flxtvdebug \
  -keyalg RSA \
  -keysize 2048 \
  -validity 10000 \
  -dname "CN=flx TV, OU=AndroidTV, O=flx, L=Local, S=Local, C=US" >/dev/null 2>&1

"${BUILD_TOOLS_DIR}/apksigner" sign \
  --ks "${KEYSTORE}" \
  --ks-pass pass:android \
  --key-pass pass:android \
  --ks-key-alias flxtvdebug \
  --v2-signing-enabled true \
  --v3-signing-enabled true \
  --out "${OUT_APK}" \
  "${BUILD_DIR}/aligned.apk"

VERIFY_OUT="$("${BUILD_TOOLS_DIR}/apksigner" verify --verbose "${OUT_APK}")"
echo "${VERIFY_OUT}" | grep -E "Verifies|Verified using v[123]"
echo "${VERIFY_OUT}" | grep -q "Verified using v2 scheme (APK Signature Scheme v2): true"
echo "${VERIFY_OUT}" | grep -q "Verified using v3 scheme (APK Signature Scheme v3): true"

APK_BYTES="$(stat -f%z "${OUT_APK}" 2>/dev/null || stat -c%s "${OUT_APK}")"
if (( APK_BYTES > MAX_APK_BYTES )); then
  echo "FAIL: Android TV APK size ${APK_BYTES} bytes exceeds limit ${MAX_APK_BYTES} bytes" >&2
  exit 1
fi

rm -rf "${BUILD_DIR}"
echo "PASS flx Android TV APK built & verified: ${OUT_APK} (${APK_BYTES} bytes <= ${MAX_APK_BYTES}, v2+v3 PASS)"
