// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 35 parity Auth-header, KV-secret/node-host, and case-insensitive user-path helpers.
internal extension FlxFeedbackSanitizerCore {
    static let sensitiveKvKeys: [String] = [
        "encryption_key", "preshared_key", "shared_secret", "client_secret", "session_token",
        "refresh_token", "presharedkey", "access_token", "signing_key", "private_key",
        "credentials", "authorization", "privatekey", "secret_key", "access_key",
        "credential", "auth_token", "set-cookie", "x-api-key", "id_token",
        "password", "api_key", "apikey", "passwd", "secret",
        "cookie", "token", "uuid", "pass", "auth", "pwd", "psk", "jwt", "key"
    ]

    static let nodeHostKvKeys: [String] = [
        "destination", "proxy_host", "server_name", "peer_host", "hostname",
        "endpoint", "upstream", "address", "server", "remote",
        "target", "dest", "host", "peer", "addr", "sni", "dst"
    ]

    static func redactAuthHeaders(_ input: String, secrets: inout Int) -> String {
        let chars = Array(input.unicodeScalars)
        var out = ""
        var i = 0
        while i < chars.count {
            if !prevIsIdent(chars, at: i), let valStart = matchAuthPrefix(chars, at: i) {
                let end = scanValueEnd(chars, from: valStart)
                let val = String(String.UnicodeScalarView(chars[valStart..<end]))
                if !val.isEmpty && !FlxFeedbackSanitizerTokens.isStrictPlaceholder(val) {
                    out += "[REDACTED_AUTH]"
                    secrets += 1
                    i = end
                    continue
                }
            }
            out.unicodeScalars.append(chars[i])
            i += 1
        }
        return out
    }

    static func hasUnredactedAuthHeader(_ input: String) -> Bool {
        let chars = Array(input.unicodeScalars)
        for i in 0..<chars.count {
            if !prevIsIdent(chars, at: i), let valStart = matchAuthPrefix(chars, at: i) {
                let end = scanValueEnd(chars, from: valStart)
                let val = String(String.UnicodeScalarView(chars[valStart..<end]))
                if !val.isEmpty && !FlxFeedbackSanitizerTokens.isStrictPlaceholder(val) {
                    return true
                }
            }
        }
        return false
    }

    static func redactSensitiveKv(
        _ input: String, keys: [String], tag: String, counter: inout Int
    ) -> String {
        let chars = Array(input.unicodeScalars)
        var out = ""
        var i = 0
        while i < chars.count {
            if !prevIsIdent(chars, at: i), let (klen, sepEnd) = matchKvPrefix(chars, at: i, keys: keys) {
                let valEnd = scanKvValueEnd(chars, from: sepEnd)
                let raw = String(String.UnicodeScalarView(chars[sepEnd..<valEnd]))
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                    .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                if !raw.isEmpty && !FlxFeedbackSanitizerTokens.isStrictPlaceholder(raw) {
                    out += String(String.UnicodeScalarView(chars[i..<(i + klen)])) + "=" + tag
                    counter += 1
                    i = valEnd
                    continue
                }
            }
            out.unicodeScalars.append(chars[i])
            i += 1
        }
        return out
    }

    static func hasUnredactedSensitiveKv(_ input: String) -> Bool {
        let chars = Array(input.unicodeScalars)
        for keySet in [sensitiveKvKeys, nodeHostKvKeys] {
            for i in 0..<chars.count {
                if !prevIsIdent(chars, at: i), let (_, sepEnd) = matchKvPrefix(chars, at: i, keys: keySet) {
                    let valEnd = scanKvValueEnd(chars, from: sepEnd)
                    let raw = String(String.UnicodeScalarView(chars[sepEnd..<valEnd]))
                        .trimmingCharacters(in: .whitespacesAndNewlines)
                        .trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
                    if !raw.isEmpty && !FlxFeedbackSanitizerTokens.isStrictPlaceholder(raw) {
                        return true
                    }
                }
            }
        }
        return false
    }

    static func redactPaths(_ input: String, paths: inout Int) -> String {
        let chars = Array(input.unicodeScalars)
        var out = ""
        var i = 0
        while i < chars.count {
            if let plen = matchUserDirPrefixLen(chars, at: i) {
                let prefix = String(String.UnicodeScalarView(chars[i..<(i + plen)]))
                let after = i + plen
                if startsWithExact(chars, at: after, lit: "[REDACTED_USER]") {
                    out += prefix + "[REDACTED_USER]"
                    i = after + 15
                    continue
                }
                var uEnd = after
                while uEnd < chars.count {
                    let ch = chars[uEnd]
                    if CharacterSet.whitespacesAndNewlines.contains(ch) || "/\\\"',;)]}".unicodeScalars.contains(ch) {
                        break
                    }
                    uEnd += 1
                }
                out += prefix
                if uEnd > after {
                    out += "[REDACTED_USER]"
                    paths += 1
                    i = uEnd
                } else {
                    i = after
                }
                continue
            }
            out.unicodeScalars.append(chars[i])
            i += 1
        }
        return out
    }

    static func hasUnredactedUserPath(_ input: String) -> Bool {
        let chars = Array(input.unicodeScalars)
        var i = 0
        while i < chars.count {
            if let plen = matchUserDirPrefixLen(chars, at: i) {
                let after = i + plen
                if startsWithExact(chars, at: after, lit: "[REDACTED_USER]") {
                    i = after + 15
                    continue
                }
                return true
            }
            i += 1
        }
        return false
    }

    private static func matchAuthPrefix(_ c: [UnicodeScalar], at i: Int) -> Int? {
        let baseLen: Int
        if matchesAsciiIgnoreCase(c, at: i, lit: "bearer") { baseLen = 6 }
        else if matchesAsciiIgnoreCase(c, at: i, lit: "basic") { baseLen = 5 }
        else { return nil }
        var p = i + baseLen
        while p < c.count && (c[p] == " " || c[p] == "\t") { p += 1 }
        return p > i + baseLen ? p : nil
    }

    private static func matchKvPrefix(_ c: [UnicodeScalar], at i: Int, keys: [String]) -> (Int, Int)? {
        for key in keys where matchesAsciiIgnoreCase(c, at: i, lit: key) {
            var p = i + key.count
            if p < c.count && (c[p] == "\"" || c[p] == "'") { p += 1 }
            while p < c.count && (c[p] == " " || c[p] == "\t") { p += 1 }
            if p < c.count && (c[p] == "=" || c[p] == ":") {
                p += 1
                while p < c.count && (c[p] == " " || c[p] == "\t") { p += 1 }
                return (key.count, p)
            }
        }
        return nil
    }

    private static func scanKvValueEnd(_ c: [UnicodeScalar], from start: Int) -> Int {
        guard start < c.count else { return start }
        if c[start] == "\"" || c[start] == "'" {
            let q = c[start]
            var i = start + 1
            while i < c.count {
                if c[i] == q { return i + 1 }
                i += 1
            }
            return c.count
        }
        return scanValueEnd(c, from: start)
    }

    private static func scanValueEnd(_ c: [UnicodeScalar], from start: Int) -> Int {
        var i = start
        var depth = 0
        while i < c.count {
            let ch = c[i]
            if ch == "[" { depth += 1 }
            else if ch == "]" {
                if depth == 0 { break }
                depth -= 1
            } else if CharacterSet.whitespacesAndNewlines.contains(ch) || ",;&\"')}".unicodeScalars.contains(ch) {
                break
            }
            i += 1
        }
        return i
    }

    private static func matchUserDirPrefixLen(_ c: [UnicodeScalar], at i: Int) -> Int? {
        if matchesAsciiIgnoreCase(c, at: i, lit: "/users/") { return 7 }
        if matchesAsciiIgnoreCase(c, at: i, lit: "/home/") { return 6 }
        if i + 11 <= c.count && isAsciiAlpha(c[i]) && c[i + 1] == ":"
            && matchesAsciiIgnoreCase(c, at: i + 2, lit: "\\\\users\\\\") { return 11 }
        if i + 9 <= c.count && isAsciiAlpha(c[i]) && c[i + 1] == ":"
            && (matchesAsciiIgnoreCase(c, at: i + 2, lit: "\\users\\") || matchesAsciiIgnoreCase(c, at: i + 2, lit: "/users/")) {
            return 9
        }
        return nil
    }
}
