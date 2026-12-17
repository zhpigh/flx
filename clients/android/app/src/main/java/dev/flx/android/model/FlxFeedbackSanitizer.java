// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Wave 30 Sovereign Feedback sanitizer and three-route preview builder (`sovereign.feedback.v1`).
 * Enforces zero silent reporting:
 * 1. Mandatory local redaction preview before any submission.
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

    private static final Pattern PEM_RE = Pattern.compile(
        "-----BEGIN [A-Za-z0-9 ]*PRIVATE KEY-----[\\s\\S]*?-----END [A-Za-z0-9 ]*PRIVATE KEY-----",
        Pattern.CASE_INSENSITIVE
    );
    private static final Pattern PROXY_URI_RE = Pattern.compile(
        "\\b(?:vless|vmess|trojan|ss|ssr|hysteria2|hy2|tuic|anytls|flx|socks5h?|ssh|tls)://\\S+",
        Pattern.CASE_INSENSITIVE
    );
    private static final Pattern HTTP_URL_RE = Pattern.compile("https?://\\S+", Pattern.CASE_INSENSITIVE);
    private static final Pattern BEARER_RE = Pattern.compile("\\bBearer\\s+[A-Za-z0-9._~+/=-]{8,}", Pattern.CASE_INSENSITIVE);
    private static final Pattern KV_SECRET_RE = Pattern.compile(
        "(\\b(?:password|passwd|secret|api_key|apikey)\\s*=\\s*)\\S+",
        Pattern.CASE_INSENSITIVE
    );
    private static final Pattern TOKEN_RE = Pattern.compile("\\b(?:ghp_[A-Za-z0-9]{12,}|sk-[A-Za-z0-9]{16,})\\b");
    private static final Pattern WG_KEY_RE = Pattern.compile("\\b[A-Za-z0-9+/]{43}=");
    private static final Pattern UUID_RE = Pattern.compile(
        "\\b[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\\b"
    );
    private static final Pattern UNIX_USER_PATH_RE = Pattern.compile("(/(?:Users|home)/)[^/\\s\"']+");
    private static final Pattern WIN_USER_PATH_RE = Pattern.compile("([A-Za-z]:\\\\Users\\\\)[^\\\\\\s\"']+");
    private static final Pattern IPV4_PORT_RE = Pattern.compile(
        "\\b(?:(?:25[0-5]|2[0-4]\\d|[01]?\\d\\d?)\\.){3}(?:25[0-5]|2[0-4]\\d|[01]?\\d\\d?)(?::\\d{1,5})?\\b"
    );

    private FlxFeedbackSanitizer() { }

    public static final class RedactionReport {
        public final int urlsStripped;
        public final int secretsStripped;
        public final int pathsStripped;
        public final int ipsStripped;
        public final int totalRedactions;
        public final boolean verified;

        public RedactionReport(int urls, int secrets, int paths, int ips, boolean verified) {
            this.urlsStripped = urls;
            this.secretsStripped = secrets;
            this.pathsStripped = paths;
            this.ipsStripped = ips;
            this.totalRedactions = urls + secrets + paths + ips;
            this.verified = verified;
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
        int[] counters = new int[4]; // 0=urls, 1=secrets, 2=paths, 3=ips
        String clean = sanitizeText(trimmed, knownHostTerms, counters);
        clean = truncateChars(clean, MAX_SUMMARY_CHARS);

        String id = makeDeterministicId(kind, clean);
        RedactionReport report = new RedactionReport(counters[0], counters[1], counters[2], counters[3], true);
        String json = "{\"schema\":\"" + SCHEMA_VERSION + "\",\"id\":\"" + id
            + "\",\"source\":\"in_app\",\"product\":\"flx\",\"kind\":\"" + kind
            + "\",\"summary\":\"" + escapeJson(clean)
            + "\",\"env\":{\"app_version\":\"0.1.0\",\"os\":\"android\",\"locale\":\""
            + escapeJson(locale == null ? "en" : locale)
            + "\",\"theme\":\"" + escapeJson(theme == null ? "system" : theme)
            + "\"},\"redaction_verified\":true}";

        String md = "## [flx][" + kind + "] " + clean + "\n\n"
            + "- Schema: `" + SCHEMA_VERSION + "`\n"
            + "- ID: `" + id + "`\n"
            + "- Redaction Verified: `true`\n"
            + "- Redactions: " + report.totalRedactions + "\n\n"
            + "### Sanitized Payload (`" + SCHEMA_VERSION + "`)\n```json\n" + json + "\n```\n";

        int relayBytes = json.getBytes(StandardCharsets.UTF_8).length;
        String ghUrl = buildCappedUrl(
            "https://github.com/" + DEFAULT_GITHUB_REPO + "/issues/new?labels=" + encode(kind)
                + "&title=" + encode("[flx][" + kind + "] " + truncateChars(clean, 80)) + "&body=",
            md,
            MAX_GITHUB_URL_LEN
        );
        String mailUrl = buildCappedUrl(
            "mailto:" + DEFAULT_FEEDBACK_EMAIL + "?subject="
                + encode("[flx][" + kind + "][" + id + "] " + truncateChars(clean, 60)) + "&body=",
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
            return new SubmitDecision(false, "INVALID_ARGUMENT:PreviewRequired", channel);
        }
        if (CHANNEL_ANONYMOUS_RELAY.equals(channel) && !preview.relayWithinLimit) {
            return new SubmitDecision(false, "INVALID_ARGUMENT:PayloadTooLarge", channel);
        }
        return new SubmitDecision(true, "OK", channel);
    }

    private static String sanitizeText(String input, List<String> knownHosts, int[] counters) {
        String s = input;
        s = replaceCount(PEM_RE, s, "[REDACTED_PRIVATE_KEY]", counters, 1);
        s = replaceCount(PROXY_URI_RE, s, "[REDACTED_PROXY_URI]", counters, 0);
        s = replaceCount(HTTP_URL_RE, s, "[REDACTED_SUB_URL]", counters, 0);
        s = replaceCount(BEARER_RE, s, "[REDACTED_AUTH]", counters, 1);
        s = replaceGroup1Count(KV_SECRET_RE, s, "[REDACTED_SECRET]", counters, 1);
        s = replaceCount(TOKEN_RE, s, "[REDACTED_TOKEN]", counters, 1);
        s = replaceCount(WG_KEY_RE, s, "[REDACTED_WG_KEY]", counters, 1);
        s = replaceCount(UUID_RE, s, "[REDACTED_UUID]", counters, 1);
        s = replaceGroup1Count(UNIX_USER_PATH_RE, s, "[REDACTED_USER]", counters, 2);
        s = replaceGroup1Count(WIN_USER_PATH_RE, s, "[REDACTED_USER]", counters, 2);
        s = replaceCount(IPV4_PORT_RE, s, "[REDACTED_IP]", counters, 3);
        if (knownHosts != null) {
            for (String host : knownHosts) {
                if (host != null && host.length() >= 4 && s.contains(host)) {
                    s = s.replace(host, "[REDACTED_NODE_HOST]");
                    counters[3]++;
                }
            }
        }
        return s;
    }

    private static String replaceCount(Pattern pat, String src, String repl, int[] counters, int idx) {
        Matcher m = pat.matcher(src);
        StringBuffer sb = new StringBuffer();
        while (m.find()) {
            counters[idx]++;
            m.appendReplacement(sb, Matcher.quoteReplacement(repl));
        }
        m.appendTail(sb);
        return sb.toString();
    }

    private static String replaceGroup1Count(Pattern pat, String src, String tailRepl, int[] counters, int idx) {
        Matcher m = pat.matcher(src);
        StringBuffer sb = new StringBuffer();
        while (m.find()) {
            counters[idx]++;
            m.appendReplacement(sb, Matcher.quoteReplacement(m.group(1) + tailRepl));
        }
        m.appendTail(sb);
        return sb.toString();
    }

    private static String normalizeKind(String raw) {
        String k = raw == null ? "" : raw.trim().toLowerCase(Locale.US);
        if ("feature".equals(k) || "request".equals(k)) return "feature";
        if ("friction".equals(k)) return "friction";
        if ("crash".equals(k)) return "crash";
        return "bug";
    }

    private static String truncateChars(String s, int maxChars) {
        if (s.length() <= maxChars) return s;
        return s.substring(0, maxChars);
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

    private static String escapeJson(String s) {
        return s.replace("\\", "\\\\").replace("\"", "\\\"").replace("\n", "\\n").replace("\r", "");
    }
}
