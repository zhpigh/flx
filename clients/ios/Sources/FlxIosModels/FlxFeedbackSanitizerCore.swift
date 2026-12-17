// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 35 parity URI, PEM, known-term, JSON-unescape, percent-decode, and ASCII scan helpers.
internal enum FlxFeedbackSanitizerCore {
    static let maxSanitizeInputChars = 8192

    static func stripControlCharsBounded(_ input: String, maxChars: Int) -> String {
        var out = ""
        out.reserveCapacity(min(input.count, maxChars))
        let scanCap = maxChars * 2
        var seen = 0
        var kept = 0
        for scalar in input.unicodeScalars {
            if seen >= scanCap || kept >= maxChars { break }
            seen += 1
            let v = scalar.value
            let isCtrl = (v < 0x20) || (v >= 0x7F && v <= 0x9F)
            if v == 0x0A || v == 0x09 || !isCtrl {
                out.unicodeScalars.append(scalar)
                kept += 1
            }
        }
        return out
    }

    static func redactPemBlocks(_ input: String, secrets: inout Int) -> String {
        let chars = Array(input.unicodeScalars)
        var out = ""
        var i = 0
        while i < chars.count {
            if let start = findAsciiIgnoreCase(chars, needle: "-----begin ", from: i) {
                out += String(String.UnicodeScalarView(chars[i..<start]))
                if let endMarker = findAsciiIgnoreCase(chars, needle: "-----end ", from: start) {
                    let tailStart = endMarker + 9
                    if let nl = findAsciiExact(chars, needle: "-----\n", from: tailStart) {
                        i = nl + 6
                    } else if let plain = findAsciiExact(chars, needle: "-----", from: tailStart) {
                        i = plain + 5
                    } else {
                        i = chars.count
                    }
                } else {
                    i = chars.count
                }
                out += "[REDACTED_PRIVATE_KEY]"
                secrets += 1
            } else {
                out += String(String.UnicodeScalarView(chars[i..<chars.count]))
                break
            }
        }
        return out
    }

    static func redactUrlsAndProxyUris(_ input: String, urls: inout Int) -> String {
        let chars = Array(input.unicodeScalars)
        var out = ""
        var i = 0
        while i < chars.count {
            let prevScheme = i > 0 && isSchemeScalar(chars[i - 1])
            if !prevScheme, let (slen, sepEnd) = matchUriScheme(chars, at: i) {
                let end = scanUriEnd(chars, from: sepEnd)
                let scheme = String(String.UnicodeScalarView(chars[i..<(i + slen)])).lowercased()
                let rawChunk = String(String.UnicodeScalarView(chars[i..<end]))
                let decoded = percentDecodeBounded(rawChunk, rounds: 2).lowercased()
                let isHttp = (scheme == "http" || scheme == "https")
                let tag: String
                if !isHttp {
                    tag = "[REDACTED_PROXY_URI]"
                } else if decoded.contains("token=") || decoded.contains("secret=")
                    || decoded.contains("subscribe") || decoded.contains("/sub") || decoded.contains("@") {
                    tag = "[REDACTED_SUB_URL]"
                } else {
                    tag = "[REDACTED_URL]"
                }
                out += tag
                urls += 1
                i = end
            } else {
                out.unicodeScalars.append(chars[i])
                i += 1
            }
        }
        return out
    }

    static func redactKnownTerms(_ input: String, terms: [String], urls: inout Int, ips: inout Int) -> String {
        let sorted = terms.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { $0.count >= 3 }
            .sorted { $0.count > $1.count }
        var cur = input
        for term in sorted {
            let isUrl = term.contains("://")
            let repl = isUrl ? "[REDACTED_SUB_URL]" : "[REDACTED_NODE_HOST]"
            let (next, hits) = replaceAsciiIgnoreCase(cur, needle: term, with: repl)
            if hits > 0 {
                if isUrl { urls += hits } else { ips += hits }
                cur = next
            }
        }
        return cur
    }

    static func unescapeJsonStrings(_ input: String) -> String {
        let chars = Array(input.unicodeScalars)
        var out = ""
        var i = 0
        while i < chars.count {
            if chars[i] == "\\", i + 1 < chars.count {
                let n = chars[i + 1]
                switch n {
                case "\\", "/", "\"": out.unicodeScalars.append(n); i += 2; continue
                case "t": out.append("\t"); i += 2; continue
                case "n": out.append("\n"); i += 2; continue
                case "r": out.append("\r"); i += 2; continue
                case "u" where i + 5 < chars.count:
                    let hex = String(String.UnicodeScalarView(chars[(i + 2)..<(i + 6)]))
                    if let v = UInt32(hex, radix: 16), let sc = UnicodeScalar(v) {
                        out.unicodeScalars.append(sc)
                        i += 6
                        continue
                    }
                default: break
                }
            }
            out.unicodeScalars.append(chars[i])
            i += 1
        }
        return out
    }

    static func percentDecodeBounded(_ input: String, rounds: Int) -> String {
        var cur = input
        for _ in 0..<rounds {
            let nxt = percentDecodeOnce(cur)
            if nxt == cur { break }
            cur = nxt
        }
        return cur
    }

    private static func percentDecodeOnce(_ input: String) -> String {
        let bytes = Array(input.utf8)
        var out: [UInt8] = []
        out.reserveCapacity(bytes.count)
        var i = 0
        while i < bytes.count {
            if bytes[i] == 0x25, i + 2 < bytes.count,
               let hi = hexVal(bytes[i + 1]), let lo = hexVal(bytes[i + 2]) {
                let v = (hi << 4) | lo
                if v < 0x80 && (v >= 0x20 || v == 0x09 || v == 0x0A) {
                    out.append(v)
                    i += 3
                    continue
                }
            }
            out.append(bytes[i])
            i += 1
        }
        return String(bytes: out, encoding: .utf8) ?? input
    }

    private static func matchUriScheme(_ c: [UnicodeScalar], at start: Int) -> (Int, Int)? {
        guard start < c.count, isAsciiAlpha(c[start]) else { return nil }
        var slen = 1
        while start + slen < c.count && slen < 32 && isSchemeScalar(c[start + slen]) { slen += 1 }
        var pos = start + slen
        guard let d1 = matchEncoded(c, at: pos, opts: [":", "%3a", "%253a"]) else { return nil }
        pos += d1
        guard let d2 = matchEncoded(c, at: pos, opts: ["/", "%2f", "%252f"]) else { return nil }
        pos += d2
        guard let d3 = matchEncoded(c, at: pos, opts: ["/", "%2f", "%252f"]) else { return nil }
        return (slen, pos + d3)
    }

    private static func matchEncoded(_ c: [UnicodeScalar], at pos: Int, opts: [String]) -> Int? {
        for opt in opts where matchesAsciiIgnoreCase(c, at: pos, lit: opt) { return opt.count }
        return nil
    }

    private static func scanUriEnd(_ c: [UnicodeScalar], from start: Int) -> Int {
        var i = start
        while i < c.count {
            let ch = c[i]
            if CharacterSet.whitespacesAndNewlines.contains(ch) || "\"'<>)]};".unicodeScalars.contains(ch) { break }
            if ch == "," {
                if i + 1 >= c.count { break }
                let nxt = c[i + 1]
                if CharacterSet.whitespacesAndNewlines.contains(nxt) || "\"')]}".unicodeScalars.contains(nxt) { break }
            }
            i += 1
        }
        return i
    }

    static func prevIsIdent(_ c: [UnicodeScalar], at i: Int) -> Bool {
        i > 0 && (isAsciiAlnum(c[i - 1]) || c[i - 1] == "_")
    }

    static func isSchemeScalar(_ s: UnicodeScalar) -> Bool {
        isAsciiAlnum(s) || s == "+" || s == "-" || s == "."
    }

    static func isAsciiAlpha(_ s: UnicodeScalar) -> Bool {
        (s.value >= 65 && s.value <= 90) || (s.value >= 97 && s.value <= 122)
    }

    static func isAsciiAlnum(_ s: UnicodeScalar) -> Bool {
        isAsciiAlpha(s) || (s.value >= 48 && s.value <= 57)
    }

    static func asciiLower(_ s: UnicodeScalar) -> UInt32 {
        (s.value >= 65 && s.value <= 90) ? s.value + 32 : s.value
    }

    static func matchesAsciiIgnoreCase(_ c: [UnicodeScalar], at off: Int, lit: String) -> Bool {
        let nb = Array(lit.unicodeScalars)
        guard off >= 0 && off + nb.count <= c.count else { return false }
        for k in 0..<nb.count where asciiLower(c[off + k]) != asciiLower(nb[k]) { return false }
        return true
    }

    static func startsWithExact(_ c: [UnicodeScalar], at off: Int, lit: String) -> Bool {
        let nb = Array(lit.unicodeScalars)
        guard off >= 0 && off + nb.count <= c.count else { return false }
        for k in 0..<nb.count where c[off + k] != nb[k] { return false }
        return true
    }

    static func findAsciiIgnoreCase(_ c: [UnicodeScalar], needle: String, from: Int) -> Int? {
        let nb = Array(needle.unicodeScalars)
        guard !nb.isEmpty && from + nb.count <= c.count else { return nil }
        for i in from...(c.count - nb.count) {
            var ok = true
            for k in 0..<nb.count where asciiLower(c[i + k]) != asciiLower(nb[k]) { ok = false; break }
            if ok { return i }
        }
        return nil
    }

    static func findAsciiExact(_ c: [UnicodeScalar], needle: String, from: Int) -> Int? {
        let nb = Array(needle.unicodeScalars)
        guard !nb.isEmpty && from + nb.count <= c.count else { return nil }
        for i in from...(c.count - nb.count) {
            var ok = true
            for k in 0..<nb.count where c[i + k] != nb[k] { ok = false; break }
            if ok { return i }
        }
        return nil
    }

    static func replaceAsciiIgnoreCase(_ input: String, needle: String, with repl: String) -> (String, Int) {
        let chars = Array(input.unicodeScalars)
        let nLen = needle.unicodeScalars.count
        guard nLen > 0 else { return (input, 0) }
        var out = ""
        var pos = 0
        var hits = 0
        while pos < chars.count {
            if let idx = findAsciiIgnoreCase(chars, needle: needle, from: pos) {
                out += String(String.UnicodeScalarView(chars[pos..<idx])) + repl
                hits += 1
                pos = idx + nLen
            } else {
                out += String(String.UnicodeScalarView(chars[pos..<chars.count]))
                break
            }
        }
        return (out, hits)
    }

    private static func hexVal(_ b: UInt8) -> UInt8? {
        if b >= 48 && b <= 57 { return b - 48 }
        if b >= 97 && b <= 102 { return b - 97 + 10 }
        if b >= 65 && b <= 70 { return b - 65 + 10 }
        return nil
    }
}
