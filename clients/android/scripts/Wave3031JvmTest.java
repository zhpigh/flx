// SPDX-License-Identifier: Apache-2.0

import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxFeedbackSanitizer.SanitizeResult;
import dev.flx.android.model.FlxFeedbackSanitizer.SubmitDecision;
import dev.flx.android.model.FlxJsonLite;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxWave3031Models;
import dev.flx.android.model.FlxWave3031Models.ActiveExitSummary;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.model.FlxWave3031Models.OutboundGroup;
import dev.flx.android.vpn.FlxRoutingEngine;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;

/**
 * JVM self-test for Android Wave 30 (sovereign.feedback.v1) + Wave 31 (multi-circle & outbound groups)
 * + Wave 38 security/privacy contract vector parity.
 * Compiled and executed by `clients/android/scripts/build-and-verify-android.sh` without entering APK.
 */
public final class Wave3031JvmTest {
    @SuppressWarnings("unchecked")
    public static void main(String[] args) throws Exception {
        // 1. Multi-circle hard isolation & progressive disclosure (single-circle auto-hide)
        CircleItem personal = CircleItem.createDefaultPersonal();
        if (FlxWave3031Models.shouldShowCircleSwitcher(Collections.singletonList(personal))) {
            throw new AssertionError("Single circle must hide switcher");
        }
        if (personal.isVpnShareEnabled() || personal.exposesSubscriptionSecrets()) {
            throw new AssertionError("VPN share must default to disabled");
        }
        String famSlug = FlxWave3031Models.makeSlug("Family Home", "circle", new HashSet<>(Collections.singletonList("personal")));
        CircleItem family = CircleItem.createIsolated(famSlug, "Family Home", 2);
        List<CircleItem> twoCircles = Arrays.asList(personal, family);
        if (!FlxWave3031Models.shouldShowCircleSwitcher(twoCircles)) {
            throw new AssertionError("Two circles must reveal switcher");
        }
        if (personal.subnetCidr.equals(family.subnetCidr) || !family.dnsSuffix.endsWith(".flx")) {
            throw new AssertionError("Isolated circles must use distinct /24 subnets and .flx suffix");
        }
        CircleItem sharedExit = family.withVpnShare(FlxWave3031Models.VPN_SHARE_EXIT_ONLY, "ai-pool");
        if (!sharedExit.isVpnShareEnabled() || sharedExit.exposesSubscriptionSecrets()) {
            throw new AssertionError("exit_only must share exit without exposing subscription secrets");
        }

        // 2. Custom Outbound Group multi-node pool + StrictHold fail-closed vs fallback_default
        FlxNode jpDown = new FlxNode("jp1", "JP-01", "vless", "203.0.113.10", 443, "JP", "Sub", "", -1);
        FlxNode sgUp = new FlxNode("sg1", "SG-01", "hy2", "203.0.113.11", 443, "SG", "Sub", "", 22);
        FlxNode usUp = new FlxNode("us1", "US-01", "anytls", "203.0.113.12", 443, "US", "Sub", "", 95);
        OutboundGroup aiPool = new OutboundGroup(
            "ai-pool", "AI Pool", "named", true,
            Arrays.asList("jp1", "sg1", "us1"),
            FlxWave3031Models.STRATEGY_FASTEST,
            FlxWave3031Models.OUTAGE_STRICT_HOLD,
            Collections.singletonList("openai.com")
        );
        if (!"sg1".equals(aiPool.resolveExit(Arrays.asList(jpDown, sgUp, usUp), "default-exit"))) {
            throw new AssertionError("Fastest strategy must pick healthy lowest-RTT node in pool");
        }
        FlxNode sgDown = new FlxNode("sg1", "SG-01", "hy2", "203.0.113.11", 443, "SG", "Sub", "", -1);
        FlxNode usDown = new FlxNode("us1", "US-01", "anytls", "203.0.113.12", 443, "US", "Sub", "", 0);
        if (!FlxWave3031Models.OUTBOUND_STRICT_HOLD_REJECT.equals(aiPool.resolveExit(Arrays.asList(jpDown, sgDown, usDown), "default-exit"))) {
            throw new AssertionError("StrictHold must fail closed when entire pool is offline");
        }
        OutboundGroup fallbackPool = new OutboundGroup(
            "fb-pool", "Fallback Pool", "named", true,
            Arrays.asList("jp1", "sg1"),
            FlxWave3031Models.STRATEGY_FAILOVER,
            FlxWave3031Models.OUTAGE_FALLBACK_DEFAULT,
            Collections.emptyList()
        );
        if (!"default-exit".equals(fallbackPool.resolveExit(Arrays.asList(jpDown, sgDown), "default-exit"))) {
            throw new AssertionError("fallback_default must fall back to default exit when pool offline");
        }

        // 3. ActiveExitSummary progressive disclosure
        ActiveExitSummary emptySummary = ActiveExitSummary.compute(Collections.emptyList(), Collections.singletonList(personal));
        if (emptySummary.capsuleVisible) {
            throw new AssertionError("Empty active exit capsule must stay hidden");
        }
        ActiveExitSummary liveSummary = ActiveExitSummary.compute(Collections.singletonList(aiPool), Arrays.asList(personal, sharedExit));
        if (!liveSummary.capsuleVisible || liveSummary.activeGroupCount != 1 || liveSummary.borrowedCircleCount != 1) {
            throw new AssertionError("Active exit capsule counts mismatch");
        }

        // 4. Authoritative contracts/feedback-contract-vectors.json assertions (redaction_vectors + utf8_cjk_vectors)
        Path vecPath = locateVectorsPath();
        String vecJson = new String(Files.readAllBytes(vecPath), StandardCharsets.UTF_8);
        Map<String, Object> vecRoot = FlxJsonLite.parseJsonObject(vecJson);
        if (vecRoot == null) {
            throw new AssertionError("Failed to parse contracts/feedback-contract-vectors.json");
        }
        List<Object> redVectors = (List<Object>) vecRoot.get("redaction_vectors");
        for (Object item : redVectors) {
            Map<String, Object> v = (Map<String, Object>) item;
            String name = (String) v.get("name");
            String raw = (String) v.get("raw_input");
            String expected = (String) v.get("expected_sanitized");
            int maxChars = ((Number) v.get("max_chars")).intValue();
            int minRed = ((Number) v.get("expected_min_redactions")).intValue();
            List<String> known = toStrList((List<Object>) v.get("known_terms"));
            List<String> forbidden = toStrList((List<Object>) v.get("forbidden_substrings"));

            SanitizeResult sr = FlxFeedbackSanitizer.sanitizeText(raw, known, maxChars);
            if (!expected.equals(sr.text)) {
                throw new AssertionError("Vector " + name + " mismatch:\n  got:      " + sr.text + "\n  expected: " + expected);
            }
            if (!sr.report.verified || sr.report.totalRedactions < minRed) {
                throw new AssertionError("Vector " + name + " redaction count/verify failed: total=" + sr.report.totalRedactions + ", verified=" + sr.report.verified);
            }
            FeedbackPreview pv = FlxFeedbackSanitizer.buildPreview("bug", raw, "zh-Hans", "dark", known);
            if (!pv.redaction.verified || !pv.relayWithinLimit) {
                throw new AssertionError("Vector " + name + " preview verifyClean failed: " + pv.redaction.verificationError);
            }
            for (String bad : forbidden) {
                if (pv.jsonPlaintext.contains(bad) || pv.markdownBundle.contains(bad)) {
                    throw new AssertionError("Vector " + name + " leaked forbidden substring: " + bad);
                }
            }
        }

        List<Object> cjkVectors = (List<Object>) vecRoot.get("utf8_cjk_vectors");
        for (Object item : cjkVectors) {
            Map<String, Object> v = (Map<String, Object>) item;
            String name = (String) v.get("name");
            List<String> known = toStrList((List<Object>) v.get("known_terms"));
            if (v.get("summary") != null) {
                String summary = (String) v.get("summary");
                FeedbackPreview pv = FlxFeedbackSanitizer.buildPreview("bug", summary, "zh-Hans", "dark", known);
                if (!pv.redaction.verified) {
                    throw new AssertionError("CJK vector " + name + " verifyClean failed: " + pv.redaction.verificationError);
                }
                for (String req : toStrList((List<Object>) v.get("expected_contains"))) {
                    if (!pv.sanitizedSummary.contains(req)) {
                        throw new AssertionError("CJK vector " + name + " missing expected substring: " + req + " in " + pv.sanitizedSummary);
                    }
                }
                for (String bad : toStrList((List<Object>) v.get("forbidden_substrings"))) {
                    if (pv.jsonPlaintext.contains(bad) || pv.markdownBundle.contains(bad)) {
                        throw new AssertionError("CJK vector " + name + " leaked: " + bad);
                    }
                }
            } else if (v.get("repeat_phrase") != null) {
                String phrase = (String) v.get("repeat_phrase");
                int repeatCount = ((Number) v.get("repeat_count")).intValue();
                int maxSum = ((Number) v.get("expected_max_summary_chars")).intValue();
                int maxGh = ((Number) v.get("expected_github_url_max_len")).intValue();
                int maxMail = ((Number) v.get("expected_mailto_url_max_len")).intValue();
                StringBuilder sb = new StringBuilder();
                for (int i = 0; i < repeatCount; i++) sb.append(phrase);
                FeedbackPreview pv = FlxFeedbackSanitizer.buildPreview("bug", sb.toString(), "zh-Hans", "dark", known);
                if (!pv.redaction.verified
                    || pv.sanitizedSummary.codePointCount(0, pv.sanitizedSummary.length()) > maxSum
                    || pv.githubIssueUrl.length() > maxGh
                    || pv.mailtoUrl.length() > maxMail
                    || pv.githubIssueUrl.endsWith("%")
                    || pv.mailtoUrl.endsWith("%")) {
                    throw new AssertionError("CJK overlong vector " + name + " failed cap/URL/verify checks");
                }
            }
        }

        // 5. Wave 35/38 extended sanitizer & fail-closed verifyClean regression checks
        String wave35Extra = "dial wireguard://k@1.2.3.4:51820 enc https%3A%2F%2Fsub.evil.example%2Fsub%3Ftoken%3Ds9 "
            + "AKIAIOSFODNN7EXAMPLE xoxb-1234567890-abcdef github_pat_1234567890abcdef "
            + "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyIn0.sig_secret_99 Basic dXNlcjpwYXNz "
            + "+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA "
            + "2001:db8::42 host=edge.private.example /users/MixedUser/cfg "
            + "-----begin rsa key-----\nUNCLOSED_KEY_DATA";
        FeedbackPreview extraPv = FlxFeedbackSanitizer.buildPreview("bug", wave35Extra, "en", "dark", Collections.singletonList("EDGE.PRIVATE.EXAMPLE"));
        if (!extraPv.redaction.verified) {
            throw new AssertionError("Wave 35 extended preview must verify clean: " + extraPv.redaction.verificationError);
        }
        String[] extraForbidden = {
            "wireguard://", "sub.evil.example", "AKIAIOSFODNN7EXAMPLE", "xoxb-1234567890",
            "github_pat_1234567890", "sig_secret_99", "dXNlcjpwYXNz",
            "+AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "2001:db8::42", "edge.private.example", "MixedUser", "UNCLOSED_KEY_DATA"
        };
        for (String bad : extraForbidden) {
            if (extraPv.jsonPlaintext.contains(bad)) {
                throw new AssertionError("Wave 35 extended secret leaked: " + bad);
            }
        }

        // Fail-closed verifyClean MUST reject raw leaks (never hardcoded true)
        String[] uncleanSamples = {
            "{\"summary\":\"leak https://evil.example/x\"}",
            "{\"summary\":\"leak https%3A%2F%2Fevil.example%2Fx\"}",
            "{\"summary\":\"leak -----BEGIN OPENSSH PRIVATE KEY-----\"}",
            "{\"summary\":\"leak password=abc123\"}",
            "{\"summary\":\"leak 203.0.113.9\"}",
            "{\"summary\":\"leak +AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"}",
            "{\"summary\":\"leak AKIAIOSFODNN7EXAMPLE\"}"
        };
        for (String unclean : uncleanSamples) {
            if (FlxFeedbackSanitizer.verifyClean(unclean, null) == null) {
                throw new AssertionError("verifyClean failed open on: " + unclean);
            }
        }

        // P1-5: JSON control-char escaping & UTF-16 surrogate-pair safe truncation
        String withCtrl = "line1\tcol2\nline2\u0007end";
        FeedbackPreview ctrlPv = FlxFeedbackSanitizer.buildPreview("bug", withCtrl, "en", "dark", null);
        if (FlxJsonLite.parseJsonObject(ctrlPv.jsonPlaintext) == null) {
            throw new AssertionError("Serialized feedback JSON with control chars must be valid RFC-8259 JSON");
        }
        StringBuilder surr = new StringBuilder();
        for (int i = 0; i < 600; i++) surr.appendCodePoint(0x20000); // supplementary CJK plane 2 (surrogate pair)
        FeedbackPreview surrPv = FlxFeedbackSanitizer.buildPreview("bug", surr.toString(), "zh-Hans", "dark", null);
        if (surrPv.sanitizedSummary.codePointCount(0, surrPv.sanitizedSummary.length()) != 500
            || Character.isHighSurrogate(surrPv.sanitizedSummary.charAt(surrPv.sanitizedSummary.length() - 1))) {
            throw new AssertionError("Surrogate-pair truncation split a UTF-16 pair");
        }

        // Consent gate
        SubmitDecision denied = FlxFeedbackSanitizer.checkSubmissionGate(false, FlxFeedbackSanitizer.CHANNEL_ANONYMOUS_RELAY, extraPv);
        if (denied.allowed || !denied.code.contains("ConsentRequired")) {
            throw new AssertionError("userConsented=false must fail closed with ConsentRequired");
        }
        SubmitDecision allowed = FlxFeedbackSanitizer.checkSubmissionGate(true, FlxFeedbackSanitizer.CHANNEL_ANONYMOUS_RELAY, extraPv);
        if (!allowed.allowed) {
            throw new AssertionError("Consented verified preview must be allowed");
        }

        // 6. P0-4: Strict JSON parsing on FlxFfiBridge fallback feedback.submit (fail closed on omitted/spaced/string)
        FlxRoutingEngine router = new FlxRoutingEngine();
        String cResp = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"circle.list\"}", router, "rule", "sg1");
        String fDenyFalse = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\",\"params\":{\"user_consented\":false}}", router, "rule", "sg1");
        String fDenySpaced = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\",\"params\":{\"user_consented\": false}}", router, "rule", "sg1");
        String fDenyOmitted = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\",\"params\":{\"summary\":\"hi\"}}", router, "rule", "sg1");
        String fDenyString = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\",\"params\":{\"user_consented\":\"true\"}}", router, "rule", "sg1");
        String fDenyNoParams = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\"}", router, "rule", "sg1");
        String fAllowTrue = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\",\"params\":{\"user_consented\": true}}", router, "rule", "sg1");
        if (!cResp.contains("\"hard_isolated\"")
            || !fDenyFalse.contains("\"UNAUTHORIZED\"")
            || !fDenySpaced.contains("\"UNAUTHORIZED\"")
            || !fDenyOmitted.contains("\"UNAUTHORIZED\"")
            || !fDenyString.contains("\"UNAUTHORIZED\"")
            || !fDenyNoParams.contains("\"UNAUTHORIZED\"")
            || !fAllowTrue.contains("\"ok\":true")) {
            throw new AssertionError("P0-4 FlxFfiBridge strict JSON feedback.submit gate failed");
        }
        System.out.println("PASS Android Wave 30+31+38 JVM self-test: Contract Vectors + Wave 35 verifyClean + Strict JSON FFI Gate OK");
    }

    private static Path locateVectorsPath() {
        Path[] candidates = new Path[] {
            Paths.get("contracts/feedback-contract-vectors.json"),
            Paths.get("../../contracts/feedback-contract-vectors.json"),
            Paths.get("../../../contracts/feedback-contract-vectors.json")
        };
        for (Path p : candidates) {
            if (Files.isRegularFile(p)) return p;
        }
        throw new AssertionError("Cannot locate contracts/feedback-contract-vectors.json from cwd=" + Paths.get("").toAbsolutePath());
    }

    private static List<String> toStrList(List<Object> raw) {
        List<String> out = new ArrayList<>();
        if (raw != null) {
            for (Object o : raw) {
                if (o instanceof String) out.add((String) o);
            }
        }
        return out;
    }
}
