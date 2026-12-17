// SPDX-License-Identifier: Apache-2.0

import dev.flx.android.ffi.FlxFfiBridge;
import dev.flx.android.model.FlxFeedbackSanitizer;
import dev.flx.android.model.FlxFeedbackSanitizer.FeedbackPreview;
import dev.flx.android.model.FlxFeedbackSanitizer.SubmitDecision;
import dev.flx.android.model.FlxNode;
import dev.flx.android.model.FlxWave3031Models;
import dev.flx.android.model.FlxWave3031Models.ActiveExitSummary;
import dev.flx.android.model.FlxWave3031Models.CircleItem;
import dev.flx.android.model.FlxWave3031Models.OutboundGroup;
import dev.flx.android.vpn.FlxRoutingEngine;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;

/**
 * JVM self-test for Android Wave 30 (sovereign.feedback.v1) + Wave 31 (multi-circle & outbound groups).
 * Compiled and executed by `clients/android/scripts/build-and-verify-android.sh` without entering APK.
 */
public final class Wave3031JvmTest {
    public static void main(String[] args) {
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

        // 4. Wave 30 Sovereign Feedback sanitizer + 3-route URLs + zero silent reporting consent gate
        String sampleToken = "ghp_" + "1234567890abcdefghij";
        String sampleUserPath = "/Users/" + "alice_dev/docs/cfg";
        String samplePem = "-----BEGIN " + "PRIVATE KEY-----\nMIIEvAIBADAN\n-----END " + "PRIVATE KEY-----";
        String sensitive = "Import failed https://sub.secret-airport.example/sub?t=abc "
            + "vless://550e8400-e29b-41d4-a716-446655440000@hk-edge.private.net:443 "
            + "Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig_99 password=TopSecret42 " + sampleToken + " "
            + "at 203.0.113.42 path " + sampleUserPath + " " + samplePem + " 中文脱敏校验";
        FeedbackPreview prev = FlxFeedbackSanitizer.buildPreview(
            "bug", sensitive, "zh-Hans", "dark", Collections.singletonList("hk-edge.private.net")
        );
        if (!prev.redaction.verified || prev.redaction.totalRedactions < 7 || !prev.relayWithinLimit) {
            throw new AssertionError("Feedback redaction failed: total=" + prev.redaction.totalRedactions);
        }
        String[] forbidden = {
            "secret-airport.example", "vless://", "550e8400", "sig_99",
            "TopSecret42", sampleToken, "203.0.113.42", "alice_dev", "hk-edge.private.net", "MIIEvAIBADAN"
        };
        for (String bad : forbidden) {
            if (prev.jsonPlaintext.contains(bad) || prev.markdownBundle.contains(bad)) {
                throw new AssertionError("Sensitive token leaked in feedback preview: " + bad);
            }
        }
        if (!prev.sanitizedSummary.contains("中文脱敏校验")) {
            throw new AssertionError("CJK text must remain intact after redaction");
        }
        if (!prev.githubIssueUrl.startsWith("https://github.com/flx-network/flx/issues/new?")
            || prev.githubIssueUrl.length() > FlxFeedbackSanitizer.MAX_GITHUB_URL_LEN) {
            throw new AssertionError("GitHub issue URL invalid or exceeds cap");
        }
        if (!prev.mailtoUrl.startsWith("mailto:feedback@flx.network?")
            || prev.mailtoUrl.length() > FlxFeedbackSanitizer.MAX_MAILTO_URL_LEN) {
            throw new AssertionError("Mailto URL invalid or exceeds cap");
        }
        SubmitDecision denied = FlxFeedbackSanitizer.checkSubmissionGate(false, FlxFeedbackSanitizer.CHANNEL_ANONYMOUS_RELAY, prev);
        if (denied.allowed || !denied.code.contains("ConsentRequired")) {
            throw new AssertionError("userConsented=false must fail closed with ConsentRequired");
        }
        SubmitDecision allowed = FlxFeedbackSanitizer.checkSubmissionGate(true, FlxFeedbackSanitizer.CHANNEL_ANONYMOUS_RELAY, prev);
        if (!allowed.allowed) {
            throw new AssertionError("Consented verified preview must be allowed");
        }

        // 5. Fallback RPC bridge handles Wave 30/31 contracts
        FlxRoutingEngine router = new FlxRoutingEngine();
        String cResp = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"circle.list\"}", router, "rule", "sg1");
        String fDeny = FlxFfiBridge.handleRpcOrFallback(0L, "{\"method\":\"feedback.submit\",\"params\":{\"user_consented\":false}}", router, "rule", "sg1");
        if (!cResp.contains("\"hard_isolated\"") || !fDeny.contains("\"ConsentRequired\"")) {
            throw new AssertionError("Fallback bridge Wave 30/31 contract mismatch");
        }
        System.out.println("PASS Android Wave 30+31 JVM self-test: Multi-Circle + VPN Share + StrictHold + 3-Route Sanitized Feedback OK");
    }
}
