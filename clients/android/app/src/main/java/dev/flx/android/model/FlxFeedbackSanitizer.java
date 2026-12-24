// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;

/**
 * Wave 30/35 Sovereign Feedback sanitizer and three-route preview builder (`sovereign.feedback.v1`).
 * Enforces zero silent reporting and Wave 35 fail-closed redaction parity:
 * 1. Mandatory local redaction + post-serialization `verifyClean` before any submission.
 * 2. Explicit `userConsented == true` gate (fails closed with `ConsentRequired` if false).
 * 3. Deterministic three routes: `anonymous-relay`, `github-url`, and `mailto` / copy bundle.
 */
public final class FlxFeedbackSanitizer {
    public static final String SCHEMA_VERSION = "sovereign.feedback.v1";
    public static final String DEFAULT_GITHUB_REPO = "flx-network/flx";
    public static final String DEFAULT_FEEDBACK_EMAIL = "feedback@flx.network";
    public static final String DEFAULT_RELAY_URL = "https://feedback.flx.network/v1/submit";
    public static final int MAX_ANONYMOUS_PAYLOAD_BYTES = 16384;
    public static final int MAX_SUMMARY_CHARS = 500;
    public static final int MAX_GITHUB_URL_LEN = 2000;
    public static final int MAX_MAILTO_URL_LEN = 1800;

    public static final String CHANNEL_ANONYMOUS_RELAY = "anonymous-relay";
    public static final String CHANNEL_GITHUB_URL = "github-url";
    public static final String CHANNEL_MAILTO = "mailto";
    public static final String CHANNEL_LOCAL_BUNDLE = "local-bundle";

    private FlxFeedbackSanitizer() { }

    public static final class RedactionReport {
        public final int urlsStripped;
        public final int secretsStripped;
        public final int pathsStripped;
        public final int ipsStripped;
        public final int totalRedactions;
        public final boolean verified;
        public final String verificationError;

        public RedactionReport(int urls, int secrets, int paths, int ips, boolean verified) {
            this(urls, secrets, paths, ips, verified, null);
        }

        public RedactionReport(int urls, int secrets, int paths, int ips, boolean verified, String verificationError) {
            this.urlsStripped = urls;
            this.secretsStripped = secrets;
            this.pathsStripped = paths;
            this.ipsStripped = ips;
            this.totalRedactions = urls + secrets + paths + ips;
            this.verified = verified;
            this.verificationError = verificationError;
        }
    }

    public static final class FeedbackPreview {
        public final String id;
        public final String kind;
        public final String sanitizedSummary;
        public final String jsonPlaintext;
        public final String markdownBundle;
        public final RedactionReport redaction;
        public final String relayEndpoint;
        public final int relayBytes;
        public final boolean relayWithinLimit;
        public final String githubIssueUrl;
        public final String mailtoUrl;

        public FeedbackPreview(
            String id,
            String kind,
            String sanitizedSummary,
            String jsonPlaintext,
            String markdownBundle,
            RedactionReport redaction,
            String relayEndpoint,
            int relayBytes,
            String githubIssueUrl,
            String mailtoUrl
        ) {
            this.id = id;
            this.kind = kind;
            this.sanitizedSummary = sanitizedSummary;
            this.jsonPlaintext = jsonPlaintext;
            this.markdownBundle = markdownBundle;
            this.redaction = redaction;
            this.relayEndpoint = relayEndpoint;
            this.relayBytes = relayBytes;
            this.relayWithinLimit = relayBytes <= MAX_ANONYMOUS_PAYLOAD_BYTES;
            this.githubIssueUrl = githubIssueUrl;
            this.mailtoUrl = mailtoUrl;
        }
    }

    public static final class SubmitDecision {
        public final boolean allowed;
        public final String code;
        public final String channel;

        public SubmitDecision(boolean allowed, String code, String channel) {
            this.allowed = allowed;
            this.code = code;
            this.channel = channel;
        }
    }

    public static final class SanitizeResult {
        public final String text;
        public final RedactionReport report;

        public SanitizeResult(String text, RedactionReport report) {
            this.text = text;
            this.report = report;
        }
    }

    public static SanitizeResult sanitizeText(String input, List<String> knownHostTerms, int maxChars) {
        int[] counters = new int[4]; // 0=urls, 1=secrets, 2=paths, 3=ips
        int scanCap = Math.min(FlxFeedbackSanitizerCore.MAX_SANITIZE_INPUT_CHARS, Math.max(512, maxChars * 4));
        String s = FlxFeedbackSanitizerCore.stripControlCharsBounded(input, scanCap);
        s = FlxFeedbackSanitizerCore.redactPemBlocks(s, counters);
        s = FlxFeedbackSanitizerCore.redactUrlsAndProxyUris(s, counters);
        s = FlxFeedbackSanitizerCore.redactKnownTerms(s, knownHostTerms, counters);
        s = FlxFeedbackSanitizerKv.redactAuthHeaders(s, counters);
        s = FlxFeedbackSanitizerKv.redactSensitiveKv(
            s, FlxFeedbackSanitizerKv.SENSITIVE_KV_KEYS, "[REDACTED_SECRET]", true, counters
        );
        s = FlxFeedbackSanitizerKv.redactSensitiveKv(
            s, FlxFeedbackSanitizerKv.NODE_HOST_KV_KEYS, "[REDACTED_NODE_HOST]", false, counters
        );
        s = FlxFeedbackSanitizerKv.redactPaths(s, counters);
        s = FlxFeedbackSanitizerTokens.redactTokensIpsAndHosts(s, counters);
        s = FlxFeedbackSanitizerCore.truncateCodePoints(s, maxChars);
        String verifyErr = FlxFeedbackSanitizerTokens.verifyClean(s, knownHostTerms);
        RedactionReport report = new RedactionReport(
            counters[0], counters[1], counters[2], counters[3], verifyErr == null, verifyErr
        );
        return new SanitizeResult(s, report);
    }

    /** Independent post-serialization fail-closed verifier. Returns null if clean, or failure reason. */
    public static String verifyClean(String serialized, List<String> knownHostTerms) {
        return FlxFeedbackSanitizerTokens.verifyClean(serialized, knownHostTerms);
    }

    public static FeedbackPreview buildPreview(
        String kindRaw,
        String rawSummary,
        String locale,
        String theme,
        List<String> knownHostTerms
    ) {
        String kind = normalizeKind(kindRaw);
        String trimmed = rawSummary == null ? "" : rawSummary.trim();
        if (trimmed.isEmpty()) {
            throw new IllegalArgumentException("EmptySummary");
        }
        SanitizeResult sumRes = sanitizeText(trimmed, knownHostTerms, MAX_SUMMARY_CHARS);
        String clean = sumRes.text;
        if (clean.trim().isEmpty()) {
            throw new IllegalArgumentException("EmptySummary");
        }
        SanitizeResult locRes = sanitizeText(locale == null ? "en" : locale, knownHostTerms, 32);
        SanitizeResult thmRes = sanitizeText(theme == null ? "system" : theme, knownHostTerms, 32);

        String id = makeDeterministicId(kind, clean);
        String verifyJson = buildPayloadJson(id, kind, clean, locRes.text, thmRes.text, false);
        String verifyErr = verifyClean(verifyJson, knownHostTerms);
        boolean verified = (verifyErr == null);

        RedactionReport report = new RedactionReport(
            sumRes.report.urlsStripped + locRes.report.urlsStripped + thmRes.report.urlsStripped,
            sumRes.report.secretsStripped + locRes.report.secretsStripped + thmRes.report.secretsStripped,
            sumRes.report.pathsStripped + locRes.report.pathsStripped + thmRes.report.pathsStripped,
            sumRes.report.ipsStripped + locRes.report.ipsStripped + thmRes.report.ipsStripped,
            verified,
            verifyErr
        );
        String json = buildPayloadJson(id, kind, clean, locRes.text, thmRes.text, verified);

        String md = "## [flx][" + kind + "] " + clean + "\n\n"
            + "- Schema: `" + SCHEMA_VERSION + "`\n"
            + "- ID: `" + id + "`\n"
            + "- Redaction Verified: `" + verified + "`\n"
            + "- Redactions: " + report.totalRedactions + "\n\n"
            + "### Sanitized Payload (`" + SCHEMA_VERSION + "`)\n```json\n" + json + "\n```\n";

        int relayBytes = json.getBytes(StandardCharsets.UTF_8).length;
        String ghUrl = buildCappedUrl(
            "https://github.com/" + DEFAULT_GITHUB_REPO + "/issues/new?labels=" + encode(kind)
                + "&title=" + encode("[flx][" + kind + "] " + FlxFeedbackSanitizerCore.truncateCodePoints(clean, 80))
                + "&body=",
            md,
            MAX_GITHUB_URL_LEN
        );
        String mailUrl = buildCappedUrl(
            "mailto:" + DEFAULT_FEEDBACK_EMAIL + "?subject="
                + encode("[flx][" + kind + "][" + id + "] " + FlxFeedbackSanitizerCore.truncateCodePoints(clean, 60))
                + "&body=",
            md,
            MAX_MAILTO_URL_LEN
        );
        return new FeedbackPreview(id, kind, clean, json, md, report, DEFAULT_RELAY_URL, relayBytes, ghUrl, mailUrl);
    }

    public static SubmitDecision checkSubmissionGate(boolean userConsented, String channel, FeedbackPreview preview) {
        if (!userConsented) {
            return new SubmitDecision(false, "UNAUTHORIZED:ConsentRequired", channel);
        }
        if (preview == null || !preview.redaction.verified) {
            return new SubmitDecision(false, "INVALID_ARGUMENT:RedactionVerificationFailed", channel);
        }
        if (verifyClean(preview.jsonPlaintext, null) != null) {
            return new SubmitDecision(false, "INVALID_ARGUMENT:RedactionVerificationFailed", channel);
        }
        if (CHANNEL_ANONYMOUS_RELAY.equals(channel) && !preview.relayWithinLimit) {
            return new SubmitDecision(false, "INVALID_ARGUMENT:PayloadTooLarge", channel);
        }
        return new SubmitDecision(true, "OK", channel);
    }

    private static String buildPayloadJson(
        String id,
        String kind,
        String cleanSummary,
        String cleanLocale,
        String cleanTheme,
        boolean verified
    ) {
        return "{\"schema\":\"" + SCHEMA_VERSION
            + "\",\"id\":\"" + FlxJsonLite.escapeJsonString(id)
            + "\",\"source\":\"in_app\",\"product\":\"flx\",\"kind\":\""
            + FlxJsonLite.escapeJsonString(kind)
            + "\",\"summary\":\"" + FlxJsonLite.escapeJsonString(cleanSummary)
            + "\",\"env\":{\"app_version\":\"0.1.0\",\"os\":\"android\",\"locale\":\""
            + FlxJsonLite.escapeJsonString(cleanLocale)
            + "\",\"theme\":\"" + FlxJsonLite.escapeJsonString(cleanTheme)
            + "\"},\"redaction_verified\":" + verified + "}";
    }

    private static String normalizeKind(String raw) {
        String k = raw == null ? "" : raw.trim().toLowerCase(Locale.US);
        if ("feature".equals(k) || "request".equals(k)) return "feature";
        if ("friction".equals(k)) return "friction";
        if ("crash".equals(k)) return "crash";
        return "bug";
    }

    private static String makeDeterministicId(String kind, String clean) {
        long h = 0xcbf29ce484222325L;
        byte[] bytes = (kind + ":" + clean).getBytes(StandardCharsets.UTF_8);
        for (byte b : bytes) {
            h ^= (b & 0xFFL);
            h *= 0x100000001b3L;
        }
        return String.format(Locale.US, "fb_%016x", h);
    }

    private static String buildCappedUrl(String prefix, String body, int maxLen) {
        int budget = Math.max(0, maxLen - prefix.length());
        String encoded = encode(body);
        if (encoded.length() <= budget) {
            return prefix + encoded;
        }
        String clipped = encoded.substring(0, budget);
        while (clipped.endsWith("%") || (clipped.length() >= 2 && clipped.charAt(clipped.length() - 2) == '%')) {
            clipped = clipped.substring(0, clipped.length() - 1);
        }
        return prefix + clipped;
    }

    private static String encode(String s) {
        try {
            return URLEncoder.encode(s, "UTF-8").replace("+", "%20");
        } catch (Exception e) {
            return "";
        }
    }
}
