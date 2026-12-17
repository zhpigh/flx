// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.net.Inet6Address;
import java.net.InetAddress;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Wave 35 parity token/IPv4/IPv6/host/key/JWT/UUID redactors and fail-closed `verifyClean`.
 */
final class FlxFeedbackSanitizerTokens {
    private static final String[] SECRET_TOKEN_PREFIXES = {
        "ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "AKIA"
    };

    private static final Set<String> COMMON_TLDS = new HashSet<>(Arrays.asList(
        "com", "net", "org", "io", "co", "edu", "gov", "mil", "int", "info", "biz", "name",
        "pro", "xyz", "top", "vip", "icu", "club", "site", "online", "store", "tech", "app",
        "dev", "cloud", "network", "systems", "services", "link", "click", "one", "me", "tv",
        "cc", "gg", "ai", "ws", "pw", "to", "in", "cn", "hk", "tw", "jp", "kr", "sg", "us",
        "uk", "de", "fr", "nl", "ca", "au", "ru", "eu", "ch", "se", "it", "es", "pl", "br",
        "tr", "id", "vn", "th", "my", "ph", "nz", "ie", "at", "be", "dk", "fi", "no", "cz",
        "pt", "mx", "ar", "cl", "za", "il", "ae", "sa", "example", "local", "localhost",
        "internal", "lan", "home", "corp", "intranet", "private", "arpa", "onion", "test",
        "invalid", "mesh"
    ));

    private static final Set<String> SAFE_FILE_EXTS = new HashSet<>(Arrays.asList(
        "rs", "json", "jsonl", "toml", "yaml", "yml", "txt", "md", "log", "sock", "token", "bak",
        "tmp", "lock", "py", "js", "ts", "swift", "cpp", "java", "css", "html", "xml", "csv",
        "ini", "cfg", "conf", "exe", "dmg", "pkg", "deb", "rpm", "zip", "tar", "gz", "png",
        "jpg", "svg", "pdf", "so", "dylib", "dll"
    ));

    private FlxFeedbackSanitizerTokens() { }

    static String redactTokensIpsAndHosts(String input, int[] counters) {
        StringBuilder out = new StringBuilder(input.length());
        int start = 0;
        boolean inTok = false;
        for (int i = 0; i < input.length(); i++) {
            char ch = input.charAt(i);
            boolean sep = Character.isWhitespace(ch) || ch >= 128 || "\"',;&(){}<>".indexOf(ch) >= 0;
            if (sep) {
                if (inTok) { out.append(transformToken(input.substring(start, i), counters)); inTok = false; }
                out.append(ch);
            } else if (!inTok) { start = i; inTok = true; }
        }
        if (inTok) out.append(transformToken(input.substring(start), counters));
        return out.toString();
    }

    private static String transformToken(String tok, int[] counters) {
        StringBuilder out = new StringBuilder(tok.length());
        String rest = tok;
        while (true) {
            String dotTrim = trimTrailingDots(rest);
            if (isStrictRedactedPlaceholder(dotTrim) || isWgBase64Key(dotTrim)) {
                out.append(transformAtomicToken(rest, counters));
                break;
            }
            int eq = rest.indexOf('=');
            if (eq >= 0) {
                out.append(transformAtomicToken(rest.substring(0, eq), counters)).append('=');
                rest = rest.substring(eq + 1);
            } else {
                out.append(transformAtomicToken(rest, counters));
                break;
            }
        }
        return out.toString();
    }

    private static String transformAtomicToken(String tok, int[] counters) {
        String clean = trimTrailingDots(tok);
        if (isStrictRedactedPlaceholder(clean)) return tok;
        if (hasSecretTokenPrefix(clean) || isJwtToken(clean)) { counters[1]++; return "[REDACTED_TOKEN]"; }
        if (isWgBase64Key(clean)) { counters[1]++; return "[REDACTED_WG_KEY]"; }
        if (isUuidToken(clean)) { counters[1]++; return "[REDACTED_UUID]"; }
        if (isNonLoopbackIpv4(tok)) { counters[3]++; return "[REDACTED_IP]"; }
        if (isNonLoopbackIpv6(tok)) { counters[3]++; return "[REDACTED_IPV6]"; }
        if (isNonLoopbackHostPort(tok)) { counters[3]++; return "[REDACTED_HOST_PORT]"; }
        if (isBareNonLoopbackHostname(tok)) { counters[3]++; return "[REDACTED_HOST]"; }
        return tok;
    }

    static String verifyClean(String serialized, List<String> knownTerms) {
        if (serialized == null) return "null serialized payload";
        String unescaped = FlxFeedbackSanitizerCore.unescapeJsonStrings(serialized);
        String decoded = FlxFeedbackSanitizerCore.percentDecodeBounded(unescaped, 2);
        String err = verifySurface(unescaped, knownTerms);
        if (err != null) return err;
        return !decoded.equals(unescaped) ? verifySurface(decoded, knownTerms) : null;
    }

    private static String verifySurface(String surface, List<String> knownTerms) {
        String lower = surface.toLowerCase(Locale.US);
        if (lower.contains("://")) return "unredacted URI scheme detected";
        if (lower.contains("?token=") || lower.contains("&token=")) return "unredacted query token parameter detected";
        if (lower.contains("-----begin ")) return "unredacted PEM key block detected";
        if (FlxFeedbackSanitizerKv.hasUnredactedAuthHeader(surface)) return "unredacted Bearer/Basic auth detected";
        if (FlxFeedbackSanitizerKv.hasUnredactedSensitiveKv(surface)) return "unredacted sensitive key-value detected";
        if (FlxFeedbackSanitizerKv.hasUnredactedUserPath(surface)) return "unredacted local user home path detected";
        if (knownTerms != null) {
            for (String term : knownTerms) {
                if (term != null && term.trim().length() >= 4
                    && lower.contains(term.trim().toLowerCase(Locale.US))) {
                    return "known sensitive term remained in payload";
                }
            }
        }
        int start = 0;
        boolean inTok = false;
        for (int i = 0; i <= surface.length(); i++) {
            boolean sep = (i == surface.length()) || Character.isWhitespace(surface.charAt(i))
                || surface.charAt(i) >= 128 || "\"',;&".indexOf(surface.charAt(i)) >= 0;
            if (sep) {
                if (inTok) {
                    String err = verifyTokenChain(surface.substring(start, i));
                    if (err != null) return err;
                    inTok = false;
                }
            } else if (!inTok) { start = i; inTok = true; }
        }
        return null;
    }

    private static String verifyTokenChain(String rawTok) {
        String rest = trimChars(rawTok, "\"',;(){}<>");
        while (!rest.isEmpty()) {
            String dotTrim = trimTrailingDots(rest);
            if (isStrictRedactedPlaceholder(dotTrim)) return null;
            if (isWgBase64Key(dotTrim)) return "unredacted WireGuard key detected";
            int eq = rest.indexOf('=');
            if (eq >= 0) {
                String err = verifyAtomicToken(rest.substring(0, eq));
                if (err != null) return err;
                rest = rest.substring(eq + 1);
            } else return verifyAtomicToken(rest);
        }
        return null;
    }

    private static String verifyAtomicToken(String rawSeg) {
        String seg = trimChars(rawSeg, "\"',;(){}<>");
        if (seg.isEmpty() || isStrictRedactedPlaceholder(trimTrailingDots(seg))) return null;
        if (seg.startsWith("[REDACTED_")) {
            int close = seg.indexOf(']');
            if (close > 0 && isStrictRedactedPlaceholder(seg.substring(0, close + 1))) seg = seg.substring(close + 1);
        }
        if (seg.isEmpty()) return null;
        if (isNonLoopbackIpv6(seg)) return "unredacted IPv6 detected";
        String tok = trimChars(seg, "[]");
        if (tok.isEmpty()) return null;
        String clean = trimTrailingDots(tok);
        if (isNonLoopbackIpv4(tok) || isNonLoopbackIpv6(tok)) return "unredacted IP or CIDR detected";
        if (isNonLoopbackHostPort(tok) || isBareNonLoopbackHostname(tok)) return "unredacted hostname detected";
        if (hasSecretTokenPrefix(clean) || isWgBase64Key(clean) || isJwtToken(clean) || isUuidToken(clean)) {
            return "unredacted key, UUID, or secret token detected";
        }
        return null;
    }

    static boolean isStrictRedactedPlaceholder(String s) {
        if (!s.startsWith("[REDACTED_") || !s.endsWith("]") || s.length() <= 11) return false;
        boolean hasUpper = false;
        for (int i = 10; i < s.length() - 1; i++) {
            char c = s.charAt(i);
            if (c >= 'A' && c <= 'Z') hasUpper = true;
            else if (!((c >= '0' && c <= '9') || c == '_')) return false;
        }
        return hasUpper;
    }

    private static boolean hasSecretTokenPrefix(String tok) {
        for (String p : SECRET_TOKEN_PREFIXES) if (tok.startsWith(p) && tok.length() >= p.length() + 6) return true;
        return false;
    }

    private static boolean isWgBase64Key(String tok) {
        int len = tok.length();
        if (len == 44 && tok.charAt(43) == '=') {
            for (int i = 0; i < 43; i++) if (!isB64UrlChar(tok.charAt(i))) return false;
            return true;
        }
        if (len == 43) {
            boolean hasDashUnder = false, hasUpper = false, hasLower = false;
            for (int i = 0; i < 43; i++) {
                char c = tok.charAt(i);
                if (!isB64UrlChar(c)) return false;
                if (c == '-' || c == '_') hasDashUnder = true;
                if (c >= 'A' && c <= 'Z') hasUpper = true;
                if (c >= 'a' && c <= 'z') hasLower = true;
            }
            return !hasDashUnder || (hasUpper && hasLower);
        }
        return false;
    }

    private static boolean isB64UrlChar(char c) {
        return FlxFeedbackSanitizerCore.isAsciiAlnum(c) || c == '+' || c == '/' || c == '-' || c == '_';
    }

    private static boolean isJwtToken(String tok) {
        if (!tok.startsWith("eyJ") || tok.length() < 30) return false;
        int d1 = tok.indexOf('.');
        int d2 = d1 > 0 ? tok.indexOf('.', d1 + 1) : -1;
        return d1 >= 10 && d2 > 0 && tok.indexOf('.', d2 + 1) < 0 && (d2 - d1 - 1) >= 10 && (tok.length() - d2 - 1) >= 6;
    }

    private static boolean isUuidToken(String tok) {
        if (tok.length() != 36) return false;
        for (int i = 0; i < 36; i++) {
            char c = tok.charAt(i);
            if (i == 8 || i == 13 || i == 18 || i == 23) { if (c != '-') return false; }
            else if (!FlxFeedbackSanitizerCore.isHexChar(c)) return false;
        }
        return true;
    }

    private static boolean isNonLoopbackIpv4(String tok) {
        String base;
        int slash = tok.indexOf('/');
        if (slash >= 0) {
            if (parseUnsignedInt(trimTrailingDots(tok.substring(slash + 1)), 32) < 0) return false;
            base = tok.substring(0, slash);
        } else {
            int colon = tok.indexOf(':');
            base = colon >= 0 ? tok.substring(0, colon) : tok;
        }
        String[] parts = trimTrailingDots(base).split("\\.", -1);
        if (parts.length != 4) return false;
        int[] o = new int[4];
        for (int i = 0; i < 4; i++) { o[i] = parseUnsignedInt(parts[i], 255); if (o[i] < 0) return false; }
        return o[0] != 127 && !(o[0] == 0 && o[1] == 0 && o[2] == 0 && o[3] == 0);
    }

    private static boolean isNonLoopbackIpv6(String tok) {
        String cand;
        if (tok.startsWith("[")) {
            int close = tok.indexOf(']');
            cand = close > 0 ? tok.substring(1, close) : "";
        } else if (tok.indexOf('/') >= 0) {
            int slash = tok.indexOf('/');
            if (parseUnsignedInt(trimTrailingDots(tok.substring(slash + 1)), 128) < 0) return false;
            cand = tok.substring(0, slash);
        } else cand = tok;
        int zone = cand.indexOf('%');
        if (zone >= 0) cand = cand.substring(0, zone);
        cand = trimTrailingDots(cand);
        if (!cand.contains(":") || !looksLikeIpv6Literal(cand)) return false;
        try {
            InetAddress addr = InetAddress.getByName(cand);
            return (addr instanceof Inet6Address) && !addr.isLoopbackAddress() && !addr.isAnyLocalAddress();
        } catch (Exception e) { return false; }
    }

    private static boolean looksLikeIpv6Literal(String s) {
        if (s.length() < 2 || s.length() > 45) return false;
        int colons = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == ':') colons++;
            else if (!FlxFeedbackSanitizerCore.isHexChar(c) && c != '.') return false;
        }
        return colons >= 2;
    }

    private static boolean isNonLoopbackHostPort(String tok) {
        int colon = tok.lastIndexOf(':');
        if (colon <= 0) return false;
        if (parseUnsignedInt(trimTrailingDots(tok.substring(colon + 1)), 65535) <= 0) return false;
        String host = trimTrailingDots(tok.substring(0, colon));
        if (host.isEmpty() || "localhost".equalsIgnoreCase(host) || "127.0.0.1".equals(host)) return false;
        int dot = host.lastIndexOf('.');
        String tld = dot >= 0 ? host.substring(dot + 1).toLowerCase(Locale.US) : "";
        return !SAFE_FILE_EXTS.contains(tld) && isValidHostnameLabels(host);
    }

    private static boolean isBareNonLoopbackHostname(String tok) {
        String host = trimTrailingDots(tok);
        if (host.length() < 4 || host.length() > 253 || "localhost".equalsIgnoreCase(host) || !isValidHostnameLabels(host)) return false;
        String[] labels = host.split("\\.", -1);
        String tld = labels[labels.length - 1].toLowerCase(Locale.US);
        if (SAFE_FILE_EXTS.contains(tld)) return false;
        return COMMON_TLDS.contains(tld) || (labels.length >= 3 && tld.length() >= 2 && tld.length() <= 12 && FlxFeedbackSanitizerCore.isAllAsciiAlpha(tld));
    }

    private static boolean isValidHostnameLabels(String host) {
        if (!host.contains(".")) return false;
        boolean hasAlpha = false;
        for (int i = 0; i < host.length(); i++) if (FlxFeedbackSanitizerCore.isAsciiAlpha(host.charAt(i))) { hasAlpha = true; break; }
        if (!hasAlpha) return false;
        String[] labels = host.split("\\.", -1);
        if (labels.length < 2) return false;
        for (String lbl : labels) {
            if (lbl.isEmpty() || lbl.length() > 63) return false;
            if (!FlxFeedbackSanitizerCore.isAsciiAlnum(lbl.charAt(0)) || !FlxFeedbackSanitizerCore.isAsciiAlnum(lbl.charAt(lbl.length() - 1))) return false;
            for (int i = 0; i < lbl.length(); i++) if (!FlxFeedbackSanitizerCore.isAsciiAlnum(lbl.charAt(i)) && lbl.charAt(i) != '-') return false;
        }
        String last = labels[labels.length - 1];
        return last.length() >= 2 && FlxFeedbackSanitizerCore.isAllAsciiAlpha(last);
    }

    private static String trimTrailingDots(String s) {
        int end = s.length();
        while (end > 0 && s.charAt(end - 1) == '.') end--;
        return s.substring(0, end);
    }

    private static String trimChars(String s, String chars) {
        int st = 0, en = s.length();
        while (st < en && chars.indexOf(s.charAt(st)) >= 0) st++;
        while (en > st && chars.indexOf(s.charAt(en - 1)) >= 0) en--;
        return s.substring(st, en);
    }

    private static int parseUnsignedInt(String s, int max) {
        if (s == null || s.isEmpty() || s.length() > 6) return -1;
        int v = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < '0' || c > '9') return -1;
            v = v * 10 + (c - '0');
            if (v > max) return -1;
        }
        return v;
    }
}
