// SPDX-License-Identifier: Apache-2.0

import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.mesh.Blake3Hasher;
import dev.flx.android.mesh.FlxMeshVirtualLan;
import dev.flx.android.mesh.Fxt1TransferClient;
import dev.flx.android.mesh.PairingCodec;
import dev.flx.android.mesh.SovereignTransferClient;
import dev.flx.android.model.FlxNode;
import dev.flx.android.qr.FlxQrDecoder;
import dev.flx.android.qr.FlxQrEncoder;
import dev.flx.android.ui.FlxEdgeSwipeBack;
import dev.flx.android.ui.FlxPopoverBubble;
import dev.flx.android.ui.FlxResponsiveLayout;
import dev.flx.android.ui.FlxTrafficMeter;
import dev.flx.android.ui.FlxOpenAccessCatalog;
import dev.flx.android.ui.FlxStrings;
import dev.flx.android.ui.FlxStringsExtra;
import dev.flx.android.ui.FlxUiKit;
import dev.flx.android.ui.SettingsSubViews;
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
        if (!tunCfg.contains("\"utun_pi_header\":false") || !tunCfg.contains("\"local_mesh_ipv4\":\"100.64.9.9\"")) {
            throw new AssertionError("FlxVpnService TUN config missing ICMP fields: " + tunCfg);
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

        // 9. Pure Apache-2.0 QR encode -> decode roundtrip (matrix, luminance image, & RS error correction)
        String[] qrPayloads = new String[] {
            created.uri,
            "vless://11111111-2222-3333-4444-555555555555@jp.flx.example:443?security=reality&sni=example.com#Tokyo-Edge-01",
            "https://sub.flx.example/api/v1/client/subscribe?token=abc123xyz789"
        };
        for (String payload : qrPayloads) {
            boolean[][] mat = FlxQrEncoder.encodeMatrix(payload);
            String decMat = FlxQrDecoder.decodeMatrix(mat);
            if (!payload.equals(decMat)) {
                throw new AssertionError("QR matrix roundtrip mismatch: got=" + decMat + " expected=" + payload);
            }
            // Synthesize scaled grayscale camera luminance frame with 4-module quiet zone & uneven lighting
            int quiet = 6;
            int scale = 5;
            int total = mat.length + quiet * 2;
            int imgSize = total * scale;
            byte[] luma = new byte[imgSize * imgSize];
            for (int y = 0; y < imgSize; y++) {
                int my = (y / scale) - quiet;
                int bias = (y * 30) / imgSize; // simulate slight vertical lighting gradient
                for (int x = 0; x < imgSize; x++) {
                    int mx = (x / scale) - quiet;
                    boolean dark = (mx >= 0 && my >= 0 && mx < mat.length && my < mat.length && mat[my][mx]);
                    int val = dark ? (20 + bias) : (220 + bias / 2);
                    luma[y * imgSize + x] = (byte) Math.min(255, val);
                }
            }
            String decImg = FlxQrDecoder.decodeLuminance(luma, imgSize, imgSize);
            if (!payload.equals(decImg)) {
                throw new AssertionError("QR luminance roundtrip mismatch: got=" + decImg + " expected=" + payload);
            }
            // Flip 2 data modules in center to verify Reed-Solomon error correction
            int mid = mat.length / 2;
            mat[mid][mid] = !mat[mid][mid];
            mat[mid][mid + 1] = !mat[mid][mid + 1];
            String decEcc = FlxQrDecoder.decodeMatrix(mat);
            if (!payload.equals(decEcc)) {
                throw new AssertionError("QR RS error-correction roundtrip failed: got=" + decEcc);
            }
        }

        // 10. 3-mode proxy (`rule` / `global` / `direct`), mobile General copy, 30-locale dynamic packs,
        //     Open Access 7-group catalog (57 mobile capabilities), and Audit Logs actor filter
        if (!FlxRoutingEngine.OUTBOUND_DIRECT.equals(router.evaluate("api.openai.com", FlxRoutingEngine.MODE_DIRECT, "Tokyo Edge 01").outbound)) {
            throw new AssertionError("Direct proxy mode must bypass proxy for non-mesh traffic");
        }
        if (FlxStrings.LOCALE_OPTIONS.length != 30) {
            throw new AssertionError("Expected 30 locale options, got " + FlxStrings.LOCALE_OPTIONS.length);
        }
        FlxStrings zhS = FlxStrings.resolve("zh-CN");
        FlxStrings enS = FlxStrings.resolve("en");
        if (!zhS.t("settings.sec_bg_conn").equals("\u540E\u53F0\u4E0E\u8FDE\u63A5")
            || !zhS.t("settings.bg_keepalive").equals("\u540E\u53F0\u4FDD\u6D3B\u4E0E\u968F\u7CFB\u7EDF\u8FDE\u63A5")
            || !zhS.t("home.mode_direct").equals("\u76F4\u8FDE")
            || !enS.t("home.mode_direct").equals("Direct")) {
            throw new AssertionError("Mobile General / 3-mode string parity check failed");
        }
        FlxStringsExtra.resetForTests();
        File tmpCache = Files.createTempDirectory("flx-android-i18n-").toFile();
        FlxStringsExtra.initCacheDir(tmpCache);
        FlxStringsExtra.setBaseUrls(Collections.singletonList("http://127.0.0.1:1/unreachable"));
        FlxStringsExtra.setTimeoutMs(300);
        if (FlxStringsExtra.fetchPackSync("fr")) throw new AssertionError("Unreachable fetch should return false silently");
        if (!"Home".equals(FlxStrings.resolve("fr").t("tab.home"))) throw new AssertionError("Failed pack must fall back silently to English");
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
        }
        FlxStringsExtra.resetForTests();
        FlxOpenAccessCatalog.OpenAccessState oa = new FlxOpenAccessCatalog.OpenAccessState();
        int capTotal = 0;
        for (FlxOpenAccessCatalog.CapGroup g : oa.groups) capTotal += g.items.size();
        if (oa.groups.size() != 7 || capTotal < 50) {
            throw new AssertionError("Open Access capability catalog mismatch: groups=" + oa.groups.size() + " items=" + capTotal);
        }
        if (!SettingsSubViews.matchesActorFilter("all", "ai")
            || !SettingsSubViews.matchesActorFilter("ai", "ai")
            || SettingsSubViews.matchesActorFilter("ai", "me")
            || !SettingsSubViews.matchesActorFilter("error", "fail")) {
            throw new AssertionError("Audit log actor filter mismatch");
        }
        if (FlxUiKit.hairlinePx(null) != 1) {
            throw new AssertionError("hairlinePx must return exact 1 physical pixel");
        }
        if (!FlxEdgeSwipeBack.shouldTriggerForTest(18f, 240f, 900f, 920f, 1080, 96, 192)
            || !FlxEdgeSwipeBack.shouldTriggerForTest(1062f, 820f, 900f, 910f, 1080, 96, 192)
            || FlxEdgeSwipeBack.shouldTriggerForTest(540f, 820f, 900f, 910f, 1080, 96, 192)
            || FlxEdgeSwipeBack.shouldTriggerForTest(18f, 220f, 900f, 1300f, 1080, 96, 192)) {
            throw new AssertionError("Edge swipe-back gesture detector failed geometry check");
        }
        if (Math.abs(FlxEdgeSwipeBack.computeProgress(540f, 1080) - 0.5f) > 0.001f
            || Math.abs(FlxEdgeSwipeBack.computeUnderlayTranslationX(0f, 1000) - (-280f)) > 0.5f
            || Math.abs(FlxEdgeSwipeBack.computeUnderlayTranslationX(1f, 1000)) > 0.001f
            || Math.abs(FlxEdgeSwipeBack.computeScrimAlpha(0f) - 0.22f) > 0.001f
            || Math.abs(FlxEdgeSwipeBack.computeScrimAlpha(1f)) > 0.001f
            || !FlxEdgeSwipeBack.shouldCommitPop(0.35f, 0f)
            || !FlxEdgeSwipeBack.shouldCommitPop(0.10f, 1100f)
            || FlxEdgeSwipeBack.shouldCommitPop(0.20f, 600f)) {
            throw new AssertionError("Interactive swipe-back physics/commit threshold failed");
        }
        if (FlxPopoverBubble.computeArrowTipX(900, 108, 400, 640, 48) != 554
            || FlxPopoverBubble.computeArrowTipX(0, 40, 36, 400, 48) != 48
            || FlxPopoverBubble.computeArrowTipX(1020, 60, 600, 444, 48) != 396) {
            throw new AssertionError("Popover arrow tip X alignment/clamping failed");
        }
        if (!"\u2193 0 B/s \u00B7 \u2191 0 B/s".equals(FlxTrafficMeter.formatPair(0L, 0L))
            || !"12.4 KB/s".equals(FlxTrafficMeter.formatSpeed(12698L))
            || !"3.8 MB/s".equals(FlxTrafficMeter.formatSpeed(3984589L))) {
            throw new AssertionError("Live traffic speed formatter mismatch");
        }
        // 3-tier live-adaptive responsive layout tests (Phone < 600, Tablet/Foldable 600..899, Expanded >= 900)
        if (FlxResponsiveLayout.resolveTier(320) != FlxResponsiveLayout.Tier.COMPACT
            || FlxResponsiveLayout.stageHorizontalPadDpForWidth(320) != 10
            || FlxResponsiveLayout.stageHorizontalPadDpForWidth(390) != 14
            || FlxResponsiveLayout.resolveTier(360) != FlxResponsiveLayout.Tier.COMPACT
            || FlxResponsiveLayout.resolveTier(599) != FlxResponsiveLayout.Tier.COMPACT
            || FlxResponsiveLayout.resolveTier(600) != FlxResponsiveLayout.Tier.MEDIUM
            || FlxResponsiveLayout.resolveTier(720) != FlxResponsiveLayout.Tier.MEDIUM
            || FlxResponsiveLayout.resolveTier(899) != FlxResponsiveLayout.Tier.MEDIUM
            || FlxResponsiveLayout.resolveTier(900) != FlxResponsiveLayout.Tier.EXPANDED
            || FlxResponsiveLayout.resolveTier(1080) != FlxResponsiveLayout.Tier.EXPANDED
            || FlxResponsiveLayout.resolveTier(1280) != FlxResponsiveLayout.Tier.EXPANDED
            || FlxResponsiveLayout.usesSidebar(FlxResponsiveLayout.Tier.COMPACT)
            || !FlxResponsiveLayout.usesSidebar(FlxResponsiveLayout.Tier.MEDIUM)
            || !FlxResponsiveLayout.usesSidebar(FlxResponsiveLayout.Tier.EXPANDED)
            || FlxResponsiveLayout.sidebarWidthDp(FlxResponsiveLayout.Tier.MEDIUM, false, 0) != 168
            || FlxResponsiveLayout.sidebarWidthDp(FlxResponsiveLayout.Tier.MEDIUM, true, 0) != 72
            || FlxResponsiveLayout.sidebarWidthDp(FlxResponsiveLayout.Tier.EXPANDED, false, 220) != 220
            || FlxResponsiveLayout.sidebarWidthDp(FlxResponsiveLayout.Tier.EXPANDED, false, 400) != 260
            || FlxResponsiveLayout.stageMaxWidthDp(FlxResponsiveLayout.Tier.EXPANDED) != 820
            || FlxResponsiveLayout.modalMaxWidthDp(FlxResponsiveLayout.Tier.MEDIUM) != 468
            || FlxResponsiveLayout.modalMaxWidthDp(FlxResponsiveLayout.Tier.COMPACT) != 0) {
            throw new AssertionError("3-tier responsive layout breakpoint or metric contract failed");
        }
        System.out.println("PASS JVM self-test: BLAKE3 + PairingCodec + Routing/3-Mode + MagicDNS + FXT1 + JNI FFI + Wave88C L1 + QR Codec + 30-Locale + OpenAccess + Audit + EdgeSwipe + PopoverArrow + LiveSpeed + 3-TierResponsive + 1px OK");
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
