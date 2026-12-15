#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Zero-Gradle native Android APK builder & verifier for flx (`dev.flx.android`).
# Uses Android SDK aapt2 + javac + d8 + zipalign + apksigner directly (target size <= 2.0 MB).

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ANDROID_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
APP_MAIN="${ANDROID_DIR}/app/src/main"
BUILD_DIR="${ANDROID_DIR}/build"
DIST_DIR="${ANDROID_DIR}/dist"
OUT_APK="${DIST_DIR}/flx-android.apk"
MAX_APK_BYTES=2097152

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

echo "==> SDK: ${SDK_ROOT}"
echo "==> Build-tools: ${BUILD_TOOLS_DIR}"
echo "==> Platform: ${ANDROID_JAR}"

rm -rf "${BUILD_DIR}"
mkdir -p "${BUILD_DIR}/gen" "${BUILD_DIR}/classes" "${BUILD_DIR}/dex" "${DIST_DIR}"

echo "==> [1/6] aapt2 compile resources"
"${BUILD_TOOLS_DIR}/aapt2" compile \
  --dir "${APP_MAIN}/res" \
  -o "${BUILD_DIR}/res.zip"

echo "==> [2/6] aapt2 link manifest & generate R.java"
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

echo "==> [3/6] javac compile pure-Java Android sources"
JAVA_SOURCES=()
while IFS= read -r f; do
  JAVA_SOURCES+=("$f")
done < <(find "${APP_MAIN}/java" "${BUILD_DIR}/gen" -name '*.java' | sort)

javac -source 11 -target 11 -encoding UTF-8 \
  -classpath "${ANDROID_JAR}" \
  -d "${BUILD_DIR}/classes" \
  "${JAVA_SOURCES[@]}"

echo "==> [4/6] JVM unit check (BLAKE3 official vectors + PairingCodec roundtrip)"
cat > "${BUILD_DIR}/JvmSelfTest.java" <<'EOF'
import dev.flx.android.mesh.Blake3Hasher;
import dev.flx.android.mesh.PairingCodec;
import java.nio.charset.StandardCharsets;

public final class JvmSelfTest {
    public static void main(String[] args) {
        String empty = Blake3Hasher.hashHex(new byte[0]);
        if (!"af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262".equals(empty)) {
            throw new AssertionError("BLAKE3 empty mismatch: " + empty);
        }
        String abc = Blake3Hasher.hashHex("abc".getBytes(StandardCharsets.UTF_8));
        if (!"6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85".equals(abc)) {
            throw new AssertionError("BLAKE3 abc mismatch: " + abc);
        }
        byte[] multi = new byte[4096];
        for (int i = 0; i < multi.length; i++) multi[i] = (byte) (i % 251);
        Blake3Hasher stream = new Blake3Hasher();
        stream.update(multi, 0, 1500);
        stream.update(multi, 1500, multi.length - 1500);
        String multiOneShot = Blake3Hasher.hashHex(multi);
        String multiStream = stream.finalizeHex();
        if (!multiOneShot.equals(multiStream)) {
            throw new AssertionError("BLAKE3 streaming mismatch");
        }
        PairingCodec.PairingSession created = PairingCodec.createLocalSession("127.0.0.1", 18443, 300);
        PairingCodec.PairingSession parsed = PairingCodec.parseInput(created.uri, created.pin);
        if (!created.routingTagHex.equals(parsed.routingTagHex)
            || !created.tokenFingerprintHex.equals(parsed.tokenFingerprintHex)) {
            throw new AssertionError("PairingCodec roundtrip mismatch");
        }
        System.out.println("PASS JVM self-test: BLAKE3 vectors + PairingCodec domain-separated SHA-256 OK");
    }
}
EOF
javac -source 11 -target 11 -encoding UTF-8 -classpath "${BUILD_DIR}/classes" -d "${BUILD_DIR}" "${BUILD_DIR}/JvmSelfTest.java"
java -cp "${BUILD_DIR}:${BUILD_DIR}/classes" JvmSelfTest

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

echo "==> [6/6] apksigner sign & verify"
KEYSTORE="${BUILD_DIR}/flx-debug.keystore"
keytool -genkeypair -noprompt \
  -keystore "${KEYSTORE}" \
  -storepass android \
  -keypass android \
  -alias flxdebug \
  -keyalg RSA \
  -keysize 2048 \
  -validity 10000 \
  -dname "CN=flx, OU=Android, O=flx, L=Local, S=Local, C=US" >/dev/null 2>&1

"${BUILD_TOOLS_DIR}/apksigner" sign \
  --ks "${KEYSTORE}" \
  --ks-pass pass:android \
  --key-pass pass:android \
  --ks-key-alias flxdebug \
  --out "${OUT_APK}" \
  "${BUILD_DIR}/aligned.apk"

"${BUILD_TOOLS_DIR}/apksigner" verify --verbose "${OUT_APK}"

APK_BYTES="$(stat -f%z "${OUT_APK}" 2>/dev/null || stat -c%s "${OUT_APK}")"
if (( APK_BYTES > MAX_APK_BYTES )); then
  echo "FAIL: APK size ${APK_BYTES} bytes exceeds limit ${MAX_APK_BYTES} bytes" >&2
  exit 1
fi

rm -rf "${BUILD_DIR}"
echo "PASS flx Android APK built & verified: ${OUT_APK} (${APK_BYTES} bytes <= ${MAX_APK_BYTES})"
