// SPDX-License-Identifier: Apache-2.0

package dev.flx.android.model;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Pure-Java strict RFC-8259 JSON parser and string escaper (zero android.jar stub dependency).
 */
public final class FlxJsonLite {
    private FlxJsonLite() { }

    /** Escapes control chars (`\t`, `\n`, `\r`, `\b`, `\f`, `< 0x20`), `\\`, and `\"`. */
    public static String escapeJsonString(String s) {
        if (s == null) return "";
        StringBuilder sb = new StringBuilder(s.length() + 16);
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '\\': sb.append("\\\\"); break;
                case '"': sb.append("\\\""); break;
                case '\b': sb.append("\\b"); break;
                case '\f': sb.append("\\f"); break;
                case '\n': sb.append("\\n"); break;
                case '\r': sb.append("\\r"); break;
                case '\t': sb.append("\\t"); break;
                default:
                    if (c < 0x20) sb.append(String.format(Locale.US, "\\u%04x", (int) c));
                    else sb.append(c);
            }
        }
        return sb.toString();
    }

    @SuppressWarnings("unchecked")
    public static Map<String, Object> parseJsonObject(String json) {
        if (json == null) return null;
        Parser p = new Parser(json);
        Object v = p.parseValue();
        p.skipWs();
        if (p.failed || p.pos != p.len || !(v instanceof Map)) return null;
        return (Map<String, Object>) v;
    }

    private static final class Parser {
        final String s;
        final int len;
        int pos = 0;
        boolean failed = false;

        Parser(String s) { this.s = s; this.len = s.length(); }

        void skipWs() {
            while (pos < len) {
                char c = s.charAt(pos);
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r') pos++;
                else break;
            }
        }

        Object parseValue() {
            skipWs();
            if (pos >= len) { failed = true; return null; }
            char c = s.charAt(pos);
            if (c == '{') return parseObject();
            if (c == '[') return parseArray();
            if (c == '"') return parseString();
            if (c == 't' && s.startsWith("true", pos)) { pos += 4; return Boolean.TRUE; }
            if (c == 'f' && s.startsWith("false", pos)) { pos += 5; return Boolean.FALSE; }
            if (c == 'n' && s.startsWith("null", pos)) { pos += 4; return null; }
            if (c == '-' || (c >= '0' && c <= '9')) return parseNumber();
            failed = true;
            return null;
        }

        Map<String, Object> parseObject() {
            pos++;
            Map<String, Object> map = new LinkedHashMap<>();
            skipWs();
            if (pos < len && s.charAt(pos) == '}') { pos++; return map; }
            while (pos < len) {
                skipWs();
                if (pos >= len || s.charAt(pos) != '"') { failed = true; return null; }
                String key = parseString();
                if (failed) return null;
                skipWs();
                if (pos >= len || s.charAt(pos) != ':') { failed = true; return null; }
                pos++;
                Object val = parseValue();
                if (failed) return null;
                map.put(key, val);
                skipWs();
                if (pos < len && s.charAt(pos) == ',') { pos++; continue; }
                if (pos < len && s.charAt(pos) == '}') { pos++; return map; }
                failed = true;
                return null;
            }
            failed = true;
            return null;
        }

        List<Object> parseArray() {
            pos++;
            List<Object> list = new ArrayList<>();
            skipWs();
            if (pos < len && s.charAt(pos) == ']') { pos++; return list; }
            while (pos < len) {
                Object val = parseValue();
                if (failed) return null;
                list.add(val);
                skipWs();
                if (pos < len && s.charAt(pos) == ',') { pos++; continue; }
                if (pos < len && s.charAt(pos) == ']') { pos++; return list; }
                failed = true;
                return null;
            }
            failed = true;
            return null;
        }

        String parseString() {
            pos++;
            StringBuilder sb = new StringBuilder();
            while (pos < len) {
                char c = s.charAt(pos++);
                if (c == '"') return sb.toString();
                if (c == '\\') {
                    if (pos >= len) { failed = true; return null; }
                    char e = s.charAt(pos++);
                    switch (e) {
                        case '"': case '\\': case '/': sb.append(e); break;
                        case 'b': sb.append('\b'); break;
                        case 'f': sb.append('\f'); break;
                        case 'n': sb.append('\n'); break;
                        case 'r': sb.append('\r'); break;
                        case 't': sb.append('\t'); break;
                        case 'u':
                            if (pos + 4 > len) { failed = true; return null; }
                            int code = FlxFeedbackSanitizerCore.parseHex4(s, pos);
                            if (code < 0) { failed = true; return null; }
                            sb.append((char) code);
                            pos += 4;
                            break;
                        default: failed = true; return null;
                    }
                } else if (c < 0x20) {
                    failed = true;
                    return null;
                } else {
                    sb.append(c);
                }
            }
            failed = true;
            return null;
        }

        Double parseNumber() {
            int start = pos;
            if (s.charAt(pos) == '-') pos++;
            while (pos < len && "0123456789.eE+-".indexOf(s.charAt(pos)) >= 0) pos++;
            try { return Double.valueOf(s.substring(start, pos)); }
            catch (NumberFormatException e) { failed = true; return null; }
        }
    }
}
