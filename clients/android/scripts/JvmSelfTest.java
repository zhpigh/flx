// SPDX-License-Identifier: Apache-2.0

import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.Blake3Hasher;
import dev.flx.android.mesh.FlxMeshVirtualLan;
import dev.flx.android.mesh.Fxt1TransferClient;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.mesh.SovereignTransferClient;
import dev.flx.android.model.FlxNode;
import dev.flx.android.ui.FlxStrings;
import dev.flx.android.ui.FlxStringsExtra;
import dev.flx.android.vpn.FlxRoutingEngine;
import dev.flx.android.vpn.FlxVpnService;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.File;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/**
 * JVM self-test executed during `build-and-verify-android.sh` (not packaged into APK).
 */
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
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(router.evaluate("https://www.baidu.com/s?wd=flx", "rule", "Tokyo Edge 01").outbound)) {
            throw new AssertionError("CN domain direct failed");
        }
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(router.evaluate("114.114.114.114", "rule", "Tokyo Edge 01").outbound)) {
            throw new AssertionError("CN GeoIP CIDR direct failed");
        }
        if (!"Tokyo Edge 01".equals(router.evaluate("api.openai.com", "rule", "Tokyo Edge 01").outbound)) {
            throw new AssertionError("Overseas rule fallback failed");
        }
        if (!FlxRoutingEngine.OUTBOUND_MESH_TUN.equals(router.evaluate("macbook.flx", "rule", "Tokyo Edge 01").outbound)) {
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
            throw new AssertionError("Auto-select exit failed");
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
        if (lan.regeneratePermanentCode().equals(oldCode) || lan.getPeer("peer-mac") == null) {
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
                    readFxt(in);
                    readFxt(in);
                    writeFxt(out, (byte) 0x02, "{\"missing_chunks\":[0]}".getBytes(StandardCharsets.UTF_8));
                    readFxt(in);
                    writeFxt(out, (byte) 0x04, new byte[]{0, 0, 0, 0, 1});
                    readFxt(in);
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

        // 6. JNI flx-ffi probe & smooth fallback when libflx_ffi.so is absent on host JVM
        FlxFfiBridge.ProbeResult ffiProbe = FlxFfiBridge.probe();
        if (ffiProbe.nativeLoaded || !FlxFfiBridge.BACKEND_BUILTIN.equals(ffiProbe.backend)) {
            throw new AssertionError("Expected builtin_light_core fallback on host JVM: " + ffiProbe.backend);
        }
        long eng = FlxFfiBridge.createEngineOrFallback("{}");
        if (eng != 0L || FlxFfiBridge.startTunnelOrFallback(eng, -1, "{}") != FlxFfiBridge.FLX_OK) {
            throw new AssertionError("Fallback lifecycle failed");
        }
        String rpcRes = FlxFfiBridge.handleRpcOrFallback(eng, "{\"method\":\"status\"}", router, "rule", "SG-Fast");
        if (!rpcRes.contains("\"builtin_light_core\"") || !rpcRes.contains("\"router_ready\":true")) {
            throw new AssertionError("Fallback RPC envelope mismatch: " + rpcRes);
        }

        // 7. Wave 86B/88C: zero fake 0ms latency guard & L1 capability summary contract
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
        // 8. Android VpnService TUN config & /dev/tun ENOTSOCK-safe protect callback
        String tunCfg = FlxVpnService.buildTunnelStartConfigJson("rule", 1400, "100.64.9.9");
        if (!tunCfg.contains("\"utun_pi_header\":false")
            || !tunCfg.contains("\"zero_vps_mesh\":true")
            || !tunCfg.contains("\"local_mesh_ipv4\":\"100.64.9.9\"")) {
            throw new AssertionError("FlxVpnService TUN config missing ICMP/Zero-VPS fields: " + tunCfg);
        }
        String tunCfgBadIp = FlxVpnService.buildTunnelStartConfigJson("global", 1400, "192.168.1.1");
        if (tunCfgBadIp.contains("local_mesh_ipv4") || !tunCfgBadIp.contains("\"mode\":\"global\"")) {
            throw new AssertionError("FlxVpnService TUN config accepted non-CGNAT IP: " + tunCfgBadIp);
        }
        int[] lastProtected = new int[] { -1 };
        FlxFfiBridge.ProtectSocketCallback cb = FlxVpnService.createSocketProtectCallback(42, fd -> {
            lastProtected[0] = fd;
            return fd == 77;
        });
        if (!cb.protectSocket(42) || lastProtected[0] != -1) {
            throw new AssertionError("TUN fd must bypass VpnService.protect ENOTSOCK check");
        }
        if (!cb.protectSocket(77) || lastProtected[0] != 77 || cb.protectSocket(88)) {
            throw new AssertionError("Outbound socket must delegate to VpnService.protect");
        }

        // 9. Dynamic language packs: 30 options, built-in zh-CN+en ONLY, dynamic load + cache + silent English fallback
        if (FlxStrings.LOCALE_OPTIONS.length != 30) {
            throw new AssertionError("Expected 30 LOCALE_OPTIONS, got " + FlxStrings.LOCALE_OPTIONS.length);
        }
        FlxStringsExtra.resetForTests();
        File tmpCache = Files.createTempDirectory("flx-android-i18n-").toFile();
        FlxStringsExtra.initCacheDir(tmpCache);
        // Uncached dynamic language MUST silently fall back to pure English (zero Chinese leak)
        FlxStringsExtra.setBaseUrls(Collections.singletonList("http://127.0.0.1:1/unreachable"));
        FlxStringsExtra.setTimeoutMs(300);
        if (FlxStringsExtra.fetchPackSync("fr")) throw new AssertionError("Unreachable fetch should return false silently");
        FlxStrings frFallback = FlxStrings.resolve("fr");
        if (!"Home".equals(frFallback.t("tab.home")) || !"Settings".equals(frFallback.t("settings.title"))) {
            throw new AssertionError("Failed dynamic pack must fall back silently to English");
        }
        // Dynamic load from repo design/i18n/packs succeeds, caches to disk, and serves native copy
        File packsDir = new File("design/i18n/packs").getAbsoluteFile();
        if (!packsDir.isDirectory()) packsDir = new File("../../design/i18n/packs").getAbsoluteFile();
        if (packsDir.isDirectory()) {
            FlxStringsExtra.setBaseUrls(Collections.singletonList(packsDir.toURI().toString()));
            for (String code : new String[]{"ja", "de", "ar", "zh-TW", "ko", "el"}) {
                if (!FlxStringsExtra.fetchPackSync(code)) throw new AssertionError("Failed to load dynamic pack: " + code);
                FlxStrings loc = FlxStrings.resolve(code);
                if (!code.equals(loc.getLang())) throw new AssertionError("Expected resolved lang " + code + ", got " + loc.getLang());
                if ("ar".equals(code) && !loc.isRtl()) throw new AssertionError("Arabic pack must be RTL");
            }
            if (!"\u30DB\u30FC\u30E0".equals(FlxStrings.resolve("ja").t("tab.home"))) throw new AssertionError("ja tab.home mismatch");
            if (!"\u9996\u9801".equals(FlxStrings.resolve("zh-TW").t("tab.home"))) throw new AssertionError("zh-TW tab.home mismatch");
        }
        FlxStringsExtra.resetForTests();
        System.out.println("PASS JVM self-test: BLAKE3 + PairingCodec + Routing/GeoIP + 100.64 MagicDNS + 3-state + FXT1 + JNI FFI + Wave88C L1 + Android ICMP TUN + Dynamic 30-Lang I18n OK");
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
