// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Locale;

/**
 * Wave 35 parity sanitizer core (URI/PEM/known-terms/unescape/percentDecode/ASCII helpers).
 */
public final class FlxFeedbackSanitizerCore {
    static final int MAX_SANITIZE_INPUT_CHARS = 8192;

    private FlxFeedbackSanitizerCore() { }

    static String stripControlCharsBounded(String input, int maxCodePoints) {
        if (input == null || input.isEmpty()) return "";
        StringBuilder out = new StringBuilder(Math.min(input.length(), maxCodePoints));
        int seen = 0, written = 0, scanLimit = maxCodePoints * 2;
        for (int i = 0; i < input.length() && seen < scanLimit && written < maxCodePoints; ) {
            int cp = input.codePointAt(i);
            i += Character.charCount(cp);
            seen++;
            if (cp == '\n' || cp == '\t' || !Character.isISOControl(cp)) {
                out.appendCodePoint(cp);
                written++;
            }
        }
        return out.toString();
    }

    static String truncateCodePoints(String s, int maxCodePoints) {
        if (s == null || maxCodePoints <= 0) return "";
        if (s.codePointCount(0, s.length()) <= maxCodePoints) return s;
        return s.substring(0, s.offsetByCodePoints(0, maxCodePoints));
    }

    static String redactPemBlocks(String input, int[] counters) {
        StringBuilder out = new StringBuilder(input.length());
        int pos = 0;
        while (pos < input.length()) {
            int start = indexOfAsciiIgnoreCase(input, "-----begin ", pos);
            if (start < 0) { out.append(input, pos, input.length()); break; }
            out.append(input, pos, start);
            int endMarker = indexOfAsciiIgnoreCase(input, "-----end ", start);
            if (endMarker >= 0) {
                int tail = endMarker + 9;
                int nl = input.indexOf("-----\n", tail);
                int plain = input.indexOf("-----", tail);
                pos = nl >= 0 ? nl + 6 : (plain >= 0 ? plain + 5 : input.length());
            } else {
                pos = input.length();
            }
            out.append("[REDACTED_PRIVATE_KEY]");
            counters[1]++;
        }
        return out.toString();
    }

    static String redactUrlsAndProxyUris(String input, int[] counters) {
        StringBuilder out = new StringBuilder(input.length());
        int i = 0, n = input.length();
        while (i < n) {
            boolean prevScheme = i > 0 && isSchemeChar(input.charAt(i - 1));
            int[] m = prevScheme ? null : matchUriScheme(input, i);
            if (m != null) {
                int end = scanUriEnd(input, m[1]);
                String scheme = input.substring(i, i + m[0]);
                String dec = percentDecodeBounded(input.substring(i, end), 2).toLowerCase(Locale.US);
                boolean isHttp = "http".equalsIgnoreCase(scheme) || "https".equalsIgnoreCase(scheme);
                String tag = !isHttp
                    ? "[REDACTED_PROXY_URI]"
                    : (dec.contains("token=") || dec.contains("secret=") || dec.contains("subscribe")
                        || dec.contains("/sub") || dec.contains("@")
                        ? "[REDACTED_SUB_URL]" : "[REDACTED_URL]");
                out.append(tag);
                counters[0]++;
                i = end;
            } else {
                out.append(input.charAt(i));
                i++;
            }
        }
        return out.toString();
    }

    private static int[] matchUriScheme(String s, int start) {
        int n = s.length();
        if (start >= n || !isAsciiAlpha(s.charAt(start))) return null;
        int slen = 1;
        while (start + slen < n && slen < 32 && isSchemeChar(s.charAt(start + slen))) slen++;
        int pos = start + slen;
        int cLen = matchEncodedToken(s, pos, ":", "%3a", "%253a");
        if (cLen < 0) return null;
        pos += cLen;
        int s1 = matchEncodedToken(s, pos, "/", "%2f", "%252f");
        if (s1 < 0) return null;
        pos += s1;
        int s2 = matchEncodedToken(s, pos, "/", "%2f", "%252f");
        if (s2 < 0) return null;
        return new int[] { slen, pos + s2 };
    }

    private static int matchEncodedToken(String s, int pos, String p1, String p2, String p3) {
        if (regionMatchesAscii(s, pos, p1)) return p1.length();
        if (regionMatchesAscii(s, pos, p2)) return p2.length();
        if (regionMatchesAscii(s, pos, p3)) return p3.length();
        return -1;
    }

    private static int scanUriEnd(String s, int start) {
        int i = start, n = s.length();
        while (i < n) {
            char ch = s.charAt(i);
            if (Character.isWhitespace(ch) || "\"'<>)]};".indexOf(ch) >= 0) break;
            if (ch == ',') {
                if (i + 1 >= n) break;
                char nxt = s.charAt(i + 1);
                if (Character.isWhitespace(nxt) || "\"')]}".indexOf(nxt) >= 0) break;
            }
            i++;
        }
        return i;
    }

    static String redactKnownTerms(String input, List<String> terms, int[] counters) {
        if (terms == null || terms.isEmpty()) return input;
        List<String> sorted = new ArrayList<>();
        for (String t : terms) if (t != null && t.trim().length() >= 3) sorted.add(t.trim());
        Collections.sort(sorted, (a, b) -> Integer.compare(b.length(), a.length()));
        String cur = input;
        for (String term : sorted) {
            boolean isUrl = term.contains("://");
            int[] hits = new int[1];
            cur = replaceAsciiIgnoreCase(cur, term, isUrl ? "[REDACTED_SUB_URL]" : "[REDACTED_NODE_HOST]", hits);
            if (hits[0] > 0) counters[isUrl ? 0 : 3] += hits[0];
        }
        return cur;
    }

    static String unescapeJsonStrings(String input) {
        StringBuilder out = new StringBuilder(input.length());
        int n = input.length();
        for (int i = 0; i < n; i++) {
            char ch = input.charAt(i);
            if (ch == '\\' && i + 1 < n) {
                char nxt = input.charAt(i + 1);
                if (nxt == '\\' || nxt == '/' || nxt == '"') { out.append(nxt); i++; continue; }
                if (nxt == 't') { out.append('\t'); i++; continue; }
                if (nxt == 'n') { out.append('\n'); i++; continue; }
                if (nxt == 'r') { out.append('\r'); i++; continue; }
                if (nxt == 'u' && i + 5 < n) {
                    int code = parseHex4(input, i + 2);
                    if (code >= 0) { out.append((char) code); i += 5; continue; }
                }
            }
            out.append(ch);
        }
        return out.toString();
    }

    static String percentDecodeBounded(String input, int rounds) {
        String cur = input;
        for (int r = 0; r < rounds; r++) {
            String nxt = percentDecodeOnce(cur);
            if (nxt.equals(cur)) break;
            cur = nxt;
        }
        return cur;
    }

    private static String percentDecodeOnce(String input) {
        byte[] bytes = input.getBytes(StandardCharsets.UTF_8);
        byte[] out = new byte[bytes.length];
        int o = 0;
        for (int i = 0; i < bytes.length; ) {
            if (bytes[i] == '%' && i + 2 < bytes.length) {
                int hi = hexVal((char) (bytes[i + 1] & 0xFF));
                int lo = hexVal((char) (bytes[i + 2] & 0xFF));
                if (hi >= 0 && lo >= 0) {
                    int v = (hi << 4) | lo;
                    if (v < 0x80 && (v >= 0x20 || v == '\t' || v == '\n')) {
                        out[o++] = (byte) v;
                        i += 3;
                        continue;
                    }
                }
            }
            out[o++] = bytes[i++];
        }
        return new String(out, 0, o, StandardCharsets.UTF_8);
    }

    static boolean prevCharIsIdent(String s, int i) {
        return i > 0 && (isAsciiAlnum(s.charAt(i - 1)) || s.charAt(i - 1) == '_');
    }

    static boolean regionMatchesAscii(String s, int off, String lit) {
        return off >= 0 && off + lit.length() <= s.length() && s.regionMatches(true, off, lit, 0, lit.length());
    }

    static int indexOfAsciiIgnoreCase(String haystack, String needle, int from) {
        int nLen = needle.length(), limit = haystack.length() - nLen;
        for (int i = from; i <= limit; i++) {
            if (haystack.regionMatches(true, i, needle, 0, nLen)) return i;
        }
        return -1;
    }

    private static String replaceAsciiIgnoreCase(String input, String needle, String repl, int[] hits) {
        StringBuilder out = new StringBuilder(input.length());
        int pos = 0, nLen = needle.length();
        while (pos < input.length()) {
            int idx = indexOfAsciiIgnoreCase(input, needle, pos);
            if (idx < 0) { out.append(input, pos, input.length()); break; }
            out.append(input, pos, idx).append(repl);
            hits[0]++;
            pos = idx + nLen;
        }
        return out.toString();
    }

    static int parseHex4(String s, int off) {
        int v = 0;
        for (int i = 0; i < 4; i++) {
            int h = hexVal(s.charAt(off + i));
            if (h < 0) return -1;
            v = (v << 4) | h;
        }
        return v;
    }

    static int hexVal(char c) {
        if (c >= '0' && c <= '9') return c - '0';
        if (c >= 'a' && c <= 'f') return c - 'a' + 10;
        if (c >= 'A' && c <= 'F') return c - 'A' + 10;
        return -1;
    }

    static boolean isHexChar(char c) { return hexVal(c) >= 0; }
    static boolean isAsciiAlpha(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }
    static boolean isAsciiAlnum(char c) { return isAsciiAlpha(c) || (c >= '0' && c <= '9'); }
    static boolean isSchemeChar(char c) { return isAsciiAlnum(c) || c == '+' || c == '-' || c == '.'; }
    static boolean isAllAsciiAlpha(String s) {
        for (int i = 0; i < s.length(); i++) if (!isAsciiAlpha(s.charAt(i))) return false;
        return !s.isEmpty();
    }
}
