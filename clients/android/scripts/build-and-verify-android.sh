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

echo "==> [1/6] aapt2 compile resources & verify lowercase flx app_name"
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

echo "==> [4/6] JVM unit check (BLAKE3 + PairingCodec + Routing/GeoIP + 100.64 MagicDNS + FXT1)"
cat > "${BUILD_DIR}/JvmSelfTest.java" <<'EOF'
import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.Blake3Hasher;
import dev.flx.android.mesh.FlxMeshVirtualLan;
import dev.flx.android.mesh.Fxt1TransferClient;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.mesh.SovereignTransferClient;
import dev.flx.android.model.FlxNode;
import dev.flx.android.vpn.FlxRoutingEngine;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Map;

public final class JvmSelfTest {
    public static void main(String[] args) throws Exception {
        // 1. BLAKE3 official vectors & streaming parity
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
        if (!Blake3Hasher.hashHex(multi).equals(stream.finalizeHex())) {
            throw new AssertionError("BLAKE3 streaming mismatch");
        }

        // 2. PairingCodec domain-separated SHA-256 roundtrip
        PairingCodec.PairingSession created = PairingCodec.createLocalSession("127.0.0.1", 18443, 300);
        PairingCodec.PairingSession parsed = PairingCodec.parseInput(created.uri, created.pin);
        if (!created.routingTagHex.equals(parsed.routingTagHex)
            || !created.tokenFingerprintHex.equals(parsed.tokenFingerprintHex)) {
            throw new AssertionError("PairingCodec roundtrip mismatch");
        }

        // 3. FlxRoutingEngine: CN direct GeoIP/domains, single-node policy, anti-self-lockout, auto-select
        FlxRoutingEngine router = new FlxRoutingEngine();
        FlxRoutingEngine.RouteDecision loopDec = router.evaluate("127.0.0.1", "global", "Tokyo Edge 01");
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(loopDec.outbound)
            || !FlxRoutingEngine.LAYER_ANTI_SELF_LOCKOUT.equals(loopDec.matchedLayer)) {
            throw new AssertionError("Anti-self-lockout failed: " + loopDec.outbound);
        }
        FlxRoutingEngine.RouteDecision cnDom = router.evaluate("https://www.baidu.com/s?wd=flx", "rule", "Tokyo Edge 01");
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(cnDom.outbound)) {
            throw new AssertionError("CN domain direct failed");
        }
        FlxRoutingEngine.RouteDecision cnIp = router.evaluate("114.114.114.114", "rule", "Tokyo Edge 01");
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(cnIp.outbound)) {
            throw new AssertionError("CN GeoIP CIDR direct failed");
        }
        FlxRoutingEngine.RouteDecision overseas = router.evaluate("api.openai.com", "rule", "Tokyo Edge 01");
        if (!"Tokyo Edge 01".equals(overseas.outbound)) {
            throw new AssertionError("Overseas rule fallback failed");
        }
        FlxRoutingEngine.RouteDecision meshDec = router.evaluate("macbook.flx", "rule", "Tokyo Edge 01");
        if (!FlxRoutingEngine.OUTBOUND_MESH_TUN.equals(meshDec.outbound)) {
            throw new AssertionError("MagicDNS .flx mesh route failed");
        }
        router.putNodePolicy(new FlxRoutingEngine.NodePolicy(
            "Tokyo Edge 01", FlxRoutingEngine.POLICY_FOLLOW_GLOBAL,
            Collections.emptyList(), Collections.singletonList("bypass.example.org")
        ));
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(router.evaluate("sub.bypass.example.org", "global", "Tokyo Edge 01").outbound)) {
            throw new AssertionError("Single-node directBypass policy failed");
        }
        FlxNode infoBanner = new FlxNode("info", "Traffic Reset: 10 Days Left", "vless", "127.0.0.1", 443, "XX", "Sub", "", 2);
        FlxNode ruleOnly = new FlxNode("ro", "US-RuleOnly", "vless", "203.0.113.10", 443, "US", "Sub", "", 10);
        FlxNode sgFast = new FlxNode("sg", "SG-Fast", "hysteria2", "203.0.113.11", 443, "SG", "Sub", "", 28);
        FlxNode jpSlow = new FlxNode("jp", "JP-Tokyo", "vless", "203.0.113.12", 443, "JP", "Sub", "", 55);
        Map<String, FlxRoutingEngine.NodePolicy> pols = new HashMap<>();
        pols.put("US-RuleOnly", new FlxRoutingEngine.NodePolicy("US-RuleOnly", FlxRoutingEngine.POLICY_RULE_ONLY, null, null));
        FlxNode autoPicked = FlxRoutingEngine.selectBestExit(Arrays.asList(infoBanner, ruleOnly, sgFast, jpSlow), pols);
        if (autoPicked == null || !"SG-Fast".equals(autoPicked.name)) {
            throw new AssertionError("Auto-select exit failed: " + (autoPicked == null ? "null" : autoPicked.name));
        }

        // 4. FlxMeshVirtualLan: 100.64.0.0/10 IPAM + .flx MagicDNS + permanent code + 3-state peer lifecycle
        FlxMeshVirtualLan lan = new FlxMeshVirtualLan("OPPO Phone", "aaaa1111bbbb2222cccc3333dddd4444", "");
        if (!FlxMeshVirtualLan.isValidCgnatHostIp(lan.getLocalIdentity().virtualIp) || !lan.getLocalIdentity().permanent) {
            throw new AssertionError("Invalid local CGNAT identity");
        }
        String oldCode = lan.getLocalIdentity().shortCode;
        FlxMeshVirtualLan.VirtualPeer mac = lan.upsertConnectedPeer(
            "peer-mac", "MacBook Pro", "11112222333344445555666677778888", "127.0.0.1", 18443
        );
        if (!mac.virtualIp.equals(lan.resolveMagicDns("macbook-pro.flx"))
            || !"macbook-pro.flx".equals(lan.resolveReversePtr(mac.reversePtr))) {
            throw new AssertionError("MagicDNS forward/reverse failed");
        }
        String rotated = lan.regeneratePermanentCode();
        if (rotated.equals(oldCode) || lan.getPeer("peer-mac") == null) {
            throw new AssertionError("Permanent code regeneration must preserve trusted peers");
        }
        lan.disconnectPeer("peer-mac");
        if (lan.resolveMagicDns("macbook-pro.flx") != null || lan.getPeer("peer-mac") == null) {
            throw new AssertionError("Disconnected peer must suspend MagicDNS while keeping record");
        }
        lan.reconnectPeer("peer-mac");
        if (!mac.virtualIp.equals(lan.resolveMagicDns("macbook-pro.flx"))) {
            throw new AssertionError("Reconnected peer must restore MagicDNS");
        }
        lan.forgetPeer("peer-mac");
        if (lan.getPeer("peer-mac") != null || lan.resolveMagicDns("macbook-pro.flx") != null) {
            throw new AssertionError("Forgotten peer must be purged");
        }

        // 5. Live loopback sovereign.transfer.v1 (FXT1) wire test
        byte[] sample = "wave27b-android-sovereign-transfer-v1".getBytes(StandardCharsets.UTF_8);
        String expectedB3 = Blake3Hasher.hashHex(sample);
        try (ServerSocket srv = new ServerSocket(0, 1, InetAddress.getByName("127.0.0.1"))) {
            int port = srv.getLocalPort();
            Thread t = new Thread(() -> {
                try (Socket s = srv.accept()) {
                    DataInputStream in = new DataInputStream(s.getInputStream());
                    DataOutputStream out = new DataOutputStream(s.getOutputStream());
                    readFxt(in); // OFFER
                    readFxt(in); // HASH_BATCH
                    writeFxt(out, (byte) 0x02, "{\"missing_chunks\":[0]}".getBytes(StandardCharsets.UTF_8));
                    readFxt(in); // CHUNK_SLICE
                    writeFxt(out, (byte) 0x04, new byte[]{0, 0, 0, 0, 1}); // CHUNK_ACK ok
                    readFxt(in); // FINALIZE
                    String done = "{\"blake3_root\":\"" + expectedB3 + "\"}";
                    writeFxt(out, (byte) 0x06, done.getBytes(StandardCharsets.UTF_8));
                } catch (Exception ignored) { }
            });
            t.start();
            SovereignTransferClient.TransferOutcome res = Fxt1TransferClient.sendFile("127.0.0.1", port, "probe.txt", sample);
            t.join(3000);
            if (!res.ok || !"sovereign.transfer.v1".equals(res.protocol)) {
                throw new AssertionError("FXT1 sovereign.transfer.v1 failed: " + res.message);
            }
        }
        // 6. JNI flx-ffi probe & smooth fallback to builtin light core when libflx_ffi.so is absent
        FlxFfiBridge.ProbeResult ffiProbe = FlxFfiBridge.probe();
        if (ffiProbe.nativeLoaded || !FlxFfiBridge.BACKEND_BUILTIN.equals(ffiProbe.backend)) {
            throw new AssertionError("Expected builtin_light_core fallback when libflx_ffi.so is absent: " + ffiProbe.backend);
        }
        long eng = FlxFfiBridge.createEngineOrFallback("{}");
        if (eng != 0L || FlxFfiBridge.startTunnelOrFallback(eng, -1, "{}") != FlxFfiBridge.FLX_OK) {
            throw new AssertionError("Fallback lifecycle failed");
        }
        String rpcRes = FlxFfiBridge.handleRpcOrFallback(eng, "{\"method\":\"status\"}", router, "rule", "SG-Fast");
        if (!rpcRes.contains("\"builtin_light_core\"") || !rpcRes.contains("\"router_ready\":true")) {
            throw new AssertionError("Fallback RPC envelope mismatch: " + rpcRes);
        }
        // 7. Wave 86B: zero fake 0ms latency guard & Wave 83-85 L1 capability summary contract
        if (!"\u2014".equals(FlxFfiBridge.formatLatencyMs(null))
            || !"\u2014".equals(FlxFfiBridge.formatLatencyMs(0))
            || !"\u2014".equals(FlxFfiBridge.formatLatencyMs(-5))
            || !"28 ms".equals(FlxFfiBridge.formatLatencyMs(28))) {
            throw new AssertionError("Wave 86B zero-fake-0ms formatter mismatch");
        }
        String l1Sum = FlxFfiBridge.l1SummaryJsonOrFallback();
        if (!l1Sum.contains("\"l1_observability\"") || !l1Sum.contains("\"zero_fake_0ms_probe\":true")
            || !l1Sum.contains("\"multipath_dtn\"") || !l1Sum.contains("\"roam_target_ms\":300")
            || !l1Sum.contains("\"strict_hold_supported\":true") || !l1Sum.contains("\"har_version\":\"1.2\"")
            || !l1Sum.contains("\"routing_5d\"") || !l1Sum.contains("\"mn_multi_exit\":true")
            || !l1Sum.contains("\"geo_hot_reload\":true") || !l1Sum.contains("\"magicdns_flx_isolated\":true")
            || !l1Sum.contains("\"anti_dpi_morph\"") || !l1Sum.contains("\"max_overhead_pct\":15")
            || !l1Sum.contains("\"utun_self_heal\"") || !l1Sum.contains("\"anti_loopback_tcp_udp_quic\":true")
            || !l1Sum.contains("\"nat_traversal\"") || !l1Sum.contains("\"multi_stun\":true")
            || !l1Sum.contains("\"upnp_pcp\":true") || !l1Sum.contains("\"relay_zero_sec_p2p_upgrade\":true")) {
            throw new AssertionError("Wave 86B/88C L1 summary fallback mismatch: " + l1Sum);
        }
        System.out.println("PASS JVM self-test: BLAKE3 + PairingCodec + Routing/GeoIP + 100.64 MagicDNS + 3-state + FXT1 + JNI FFI + Wave88C L1 OK");
    }

    private static void readFxt(DataInputStream in) throws Exception {
        byte[] hdr = new byte[4];
        in.readFully(hdr);
        in.readByte();
        int len = in.readInt();
        byte[] body = new byte[len];
        in.readFully(body);
    }

    private static void writeFxt(DataOutputStream out, byte type, byte[] payload) throws Exception {
        out.write(new byte[]{'F', 'X', 'T', '1'});
        out.writeByte(type);
        out.writeInt(payload.length);
        out.write(payload);
        out.flush();
    }
}
EOF
javac -source 11 -target 11 -encoding UTF-8 -classpath "${ANDROID_JAR}:${BUILD_DIR}/classes" -d "${BUILD_DIR}" "${BUILD_DIR}/JvmSelfTest.java" "${SCRIPT_DIR}/Wave3031JvmTest.java"
java -cp "${BUILD_DIR}:${BUILD_DIR}/classes:${ANDROID_JAR}" JvmSelfTest
java -cp "${BUILD_DIR}:${BUILD_DIR}/classes:${ANDROID_JAR}" Wave3031JvmTest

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
