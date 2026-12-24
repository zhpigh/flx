// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

/**
 * Wave 35 parity Auth-header, KV-secret/node-host, and case-insensitive user-path helpers.
 */
final class FlxFeedbackSanitizerKv {
    static final String[] SENSITIVE_KV_KEYS = {
        "encryption_key", "preshared_key", "shared_secret", "client_secret", "session_token",
        "refresh_token", "presharedkey", "access_token", "signing_key", "private_key",
        "credentials", "authorization", "privatekey", "secret_key", "access_key",
        "credential", "auth_token", "set-cookie", "x-api-key", "id_token",
        "password", "api_key", "apikey", "passwd", "secret",
        "cookie", "token", "uuid", "pass", "auth", "pwd", "psk", "jwt", "key"
    };

    static final String[] NODE_HOST_KV_KEYS = {
        "destination", "proxy_host", "server_name", "peer_host", "hostname",
        "endpoint", "upstream", "address", "server", "remote",
        "target", "dest", "host", "peer", "addr", "sni", "dst"
    };

    private FlxFeedbackSanitizerKv() { }

    static String redactAuthHeaders(String input, int[] counters) {
        StringBuilder out = new StringBuilder(input.length());
        int i = 0, n = input.length();
        while (i < n) {
            if (!FlxFeedbackSanitizerCore.prevCharIsIdent(input, i)) {
                int valStart = matchAuthPrefix(input, i);
                if (valStart > i) {
                    int end = scanValueEnd(input, valStart);
                    String val = input.substring(valStart, end);
                    if (!val.isEmpty() && !FlxFeedbackSanitizerTokens.isStrictRedactedPlaceholder(val)) {
                        out.append("[REDACTED_AUTH]");
                        counters[1]++;
                        i = end;
                        continue;
                    }
                }
            }
            out.append(input.charAt(i));
            i++;
        }
        return out.toString();
    }

    static boolean hasUnredactedAuthHeader(String input) {
        for (int i = 0; i < input.length(); i++) {
            if (!FlxFeedbackSanitizerCore.prevCharIsIdent(input, i)) {
                int valStart = matchAuthPrefix(input, i);
                if (valStart > i) {
                    String val = input.substring(valStart, scanValueEnd(input, valStart));
                    if (!val.isEmpty() && !FlxFeedbackSanitizerTokens.isStrictRedactedPlaceholder(val)) return true;
                }
            }
        }
        return false;
    }

    static String redactSensitiveKv(String input, String[] keys, String tag, boolean isSecret, int[] counters) {
        StringBuilder out = new StringBuilder(input.length());
        int i = 0, n = input.length();
        while (i < n) {
            if (!FlxFeedbackSanitizerCore.prevCharIsIdent(input, i)) {
                int[] m = matchKvPrefix(input, i, keys);
                if (m != null) {
                    int valEnd = scanKvValueEnd(input, m[1]);
                    String valRaw = trimQuotes(input.substring(m[1], valEnd).trim());
                    if (!valRaw.isEmpty() && !FlxFeedbackSanitizerTokens.isStrictRedactedPlaceholder(valRaw)) {
                        out.append(input, i, i + m[0]).append('=').append(tag);
                        counters[isSecret ? 1 : 3]++;
                        i = valEnd;
                        continue;
                    }
                }
            }
            out.append(input.charAt(i));
            i++;
        }
        return out.toString();
    }

    static boolean hasUnredactedSensitiveKv(String input) {
        String[][] sets = new String[][] { SENSITIVE_KV_KEYS, NODE_HOST_KV_KEYS };
        for (String[] keys : sets) {
            for (int i = 0; i < input.length(); i++) {
                if (!FlxFeedbackSanitizerCore.prevCharIsIdent(input, i)) {
                    int[] m = matchKvPrefix(input, i, keys);
                    if (m != null) {
                        int valEnd = scanKvValueEnd(input, m[1]);
                        String valRaw = trimQuotes(input.substring(m[1], valEnd).trim());
                        if (!valRaw.isEmpty() && !FlxFeedbackSanitizerTokens.isStrictRedactedPlaceholder(valRaw)) return true;
                    }
                }
            }
        }
        return false;
    }

    static String redactPaths(String input, int[] counters) {
        StringBuilder out = new StringBuilder(input.length());
        int i = 0, n = input.length();
        while (i < n) {
            int plen = matchUserDirPrefixLen(input, i);
            if (plen > 0) {
                String prefix = input.substring(i, i + plen);
                int after = i + plen;
                if (input.startsWith("[REDACTED_USER]", after)) {
                    out.append(prefix).append("[REDACTED_USER]");
                    i = after + 15;
                    continue;
                }
                int uEnd = after;
                while (uEnd < n && !Character.isWhitespace(input.charAt(uEnd))
                    && "/\\\"',;)]}".indexOf(input.charAt(uEnd)) < 0) {
                    uEnd++;
                }
                out.append(prefix);
                if (uEnd > after) { out.append("[REDACTED_USER]"); counters[2]++; i = uEnd; }
                else i = after;
                continue;
            }
            out.append(input.charAt(i));
            i++;
        }
        return out.toString();
    }

    static boolean hasUnredactedUserPath(String s) {
        int i = 0;
        while (i < s.length()) {
            int plen = matchUserDirPrefixLen(s, i);
            if (plen > 0) {
                int after = i + plen;
                if (s.startsWith("[REDACTED_USER]", after)) { i = after + 15; continue; }
                return true;
            }
            i++;
        }
        return false;
    }

    private static int matchAuthPrefix(String s, int i) {
        int baseLen = FlxFeedbackSanitizerCore.regionMatchesAscii(s, i, "bearer") ? 6
            : (FlxFeedbackSanitizerCore.regionMatchesAscii(s, i, "basic") ? 5 : -1);
        if (baseLen < 0) return -1;
        int p = i + baseLen;
        while (p < s.length() && (s.charAt(p) == ' ' || s.charAt(p) == '\t')) p++;
        return p > i + baseLen ? p : -1;
    }

    private static int[] matchKvPrefix(String s, int i, String[] keys) {
        for (String key : keys) {
            if (FlxFeedbackSanitizerCore.regionMatchesAscii(s, i, key)) {
                int p = i + key.length();
                if (p < s.length() && (s.charAt(p) == '"' || s.charAt(p) == '\'')) p++;
                while (p < s.length() && (s.charAt(p) == ' ' || s.charAt(p) == '\t')) p++;
                if (p < s.length() && (s.charAt(p) == '=' || s.charAt(p) == ':')) {
                    p++;
                    while (p < s.length() && (s.charAt(p) == ' ' || s.charAt(p) == '\t')) p++;
                    return new int[] { key.length(), p };
                }
            }
        }
        return null;
    }

    private static int scanKvValueEnd(String s, int start) {
        if (start < s.length() && (s.charAt(start) == '"' || s.charAt(start) == '\'')) {
            int close = s.indexOf(s.charAt(start), start + 1);
            return close >= 0 ? close + 1 : s.length();
        }
        return scanValueEnd(s, start);
    }

    private static int scanValueEnd(String s, int start) {
        int i = start, depth = 0;
        while (i < s.length()) {
            char ch = s.charAt(i);
            if (ch == '[') depth++;
            else if (ch == ']') { if (depth == 0) break; depth--; }
            else if (Character.isWhitespace(ch) || ",;&\"')}".indexOf(ch) >= 0) break;
            i++;
        }
        return i;
    }

    private static int matchUserDirPrefixLen(String s, int i) {
        if (FlxFeedbackSanitizerCore.regionMatchesAscii(s, i, "/users/")) return 7;
        if (FlxFeedbackSanitizerCore.regionMatchesAscii(s, i, "/home/")) return 6;
        if (i + 11 <= s.length() && FlxFeedbackSanitizerCore.isAsciiAlpha(s.charAt(i)) && s.charAt(i + 1) == ':'
            && FlxFeedbackSanitizerCore.regionMatchesAscii(s, i + 2, "\\\\users\\\\")) return 11;
        if (i + 9 <= s.length() && FlxFeedbackSanitizerCore.isAsciiAlpha(s.charAt(i)) && s.charAt(i + 1) == ':'
            && (FlxFeedbackSanitizerCore.regionMatchesAscii(s, i + 2, "\\users\\")
                || FlxFeedbackSanitizerCore.regionMatchesAscii(s, i + 2, "/users/"))) return 9;
        return 0;
    }

    private static String trimQuotes(String s) {
        int st = 0, en = s.length();
        while (st < en && (s.charAt(st) == '"' || s.charAt(st) == '\'')) st++;
        while (en > st && (s.charAt(en - 1) == '"' || s.charAt(en - 1) == '\'')) en--;
        return s.substring(st, en);
    }
}
