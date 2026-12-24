// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 35 parity token/IPv4/IPv6/host/key/JWT/UUID redactor and fail-closed `verifyClean` verifier.
internal enum FlxFeedbackSanitizerTokens {
    private static let secretTokenPrefixes = [
        "ghp_", "gho_", "ghu_", "ghs_", "github_pat_", "sk-", "xoxb-", "xoxp-", "AKIA"
    ]

    private static let commonTlds: Set<String> = [
        "com", "net", "org", "io", "co", "edu", "gov", "mil", "int", "info", "biz", "name",
        "pro", "xyz", "top", "vip", "icu", "club", "site", "online", "store", "tech", "app",
        "dev", "cloud", "network", "systems", "services", "link", "click", "one", "me", "tv",
        "cc", "gg", "ai", "ws", "pw", "to", "in", "cn", "hk", "tw", "jp", "kr", "sg", "us",
        "uk", "de", "fr", "nl", "ca", "au", "ru", "eu", "ch", "se", "it", "es", "pl", "br",
        "tr", "id", "vn", "th", "my", "ph", "nz", "ie", "at", "be", "dk", "fi", "no", "cz",
        "pt", "mx", "ar", "cl", "za", "il", "ae", "sa", "example", "local", "localhost",
        "internal", "lan", "home", "corp", "intranet", "private", "arpa", "onion", "test",
        "invalid", "mesh"
    ]

    private static let safeFileExts: Set<String> = [
        "rs", "json", "jsonl", "toml", "yaml", "yml", "txt", "md", "log", "sock", "token", "bak",
        "tmp", "lock", "py", "js", "ts", "swift", "cpp", "java", "css", "html", "xml", "csv",
        "ini", "cfg", "conf", "exe", "dmg", "pkg", "deb", "rpm", "zip", "tar", "gz", "png",
        "jpg", "svg", "pdf", "so", "dylib", "dll"
    ]

    static func isStrictPlaceholder(_ s: String) -> Bool {
        guard s.hasPrefix("[REDACTED_"), s.hasSuffix("]"), s.count > 11 else { return false }
        let start = s.index(s.startIndex, offsetBy: 10)
        let end = s.index(before: s.endIndex)
        let inner = s[start..<end]
        var hasUpper = false
        for b in inner.utf8 {
            if b >= 65 && b <= 90 { hasUpper = true }
            else if !((b >= 48 && b <= 57) || b == 95) { return false }
        }
        return hasUpper
    }

    static func redactTokensIpsAndHosts(_ input: String, secrets: inout Int, ips: inout Int) -> String {
        var out = ""
        var buf = ""
        for sc in input.unicodeScalars {
            let isSep = CharacterSet.whitespacesAndNewlines.contains(sc)
                || sc.value >= 128
                || "\"',;&(){}<>".unicodeScalars.contains(sc)
            if isSep {
                if !buf.isEmpty {
                    out += transformToken(buf, secrets: &secrets, ips: &ips)
                    buf = ""
                }
                out.unicodeScalars.append(sc)
            } else {
                buf.unicodeScalars.append(sc)
            }
        }
        if !buf.isEmpty {
            out += transformToken(buf, secrets: &secrets, ips: &ips)
        }
        return out
    }

    private static func transformToken(_ tok: String, secrets: inout Int, ips: inout Int) -> String {
        var out = ""
        var rest = tok
        while true {
            let dotTrimmed = trimTrailingDots(rest)
            if isStrictPlaceholder(dotTrimmed) || isWgBase64Key(dotTrimmed) {
                out += transformAtomic(rest, secrets: &secrets, ips: &ips)
                break
            }
            if let eq = rest.firstIndex(of: "=") {
                out += transformAtomic(String(rest[..<eq]), secrets: &secrets, ips: &ips) + "="
                rest = String(rest[rest.index(after: eq)...])
            } else {
                out += transformAtomic(rest, secrets: &secrets, ips: &ips)
                break
            }
        }
        return out
    }

    private static func transformAtomic(_ tok: String, secrets: inout Int, ips: inout Int) -> String {
        let clean = trimTrailingDots(tok)
        if isStrictPlaceholder(clean) { return tok }
        if hasSecretTokenPrefix(clean) || isJwtToken(clean) { secrets += 1; return "[REDACTED_TOKEN]" }
        if isWgBase64Key(clean) { secrets += 1; return "[REDACTED_WG_KEY]" }
        if isUuidToken(clean) { secrets += 1; return "[REDACTED_UUID]" }
        if isNonLoopbackIpv4(tok) { ips += 1; return "[REDACTED_IP]" }
        if isNonLoopbackIpv6(tok) { ips += 1; return "[REDACTED_IPV6]" }
        if isNonLoopbackHostPort(tok) { ips += 1; return "[REDACTED_HOST_PORT]" }
        if isBareNonLoopbackHostname(tok) { ips += 1; return "[REDACTED_HOST]" }
        return tok
    }

    static func verifyClean(_ serialized: String, knownTerms: [String]) -> String? {
        let unescaped = FlxFeedbackSanitizerCore.unescapeJsonStrings(serialized)
        let decoded = FlxFeedbackSanitizerCore.percentDecodeBounded(unescaped, rounds: 2)
        if let err = verifySurface(unescaped, knownTerms: knownTerms) { return err }
        if decoded != unescaped, let err = verifySurface(decoded, knownTerms: knownTerms) { return err }
        return nil
    }

    private static func verifySurface(_ surface: String, knownTerms: [String]) -> String? {
        let lower = surface.lowercased()
        if lower.contains("://") { return "unredacted URI scheme detected" }
        if lower.contains("?token=") || lower.contains("&token=") { return "unredacted query token parameter detected" }
        if lower.contains("-----begin ") { return "unredacted PEM key block detected" }
        if FlxFeedbackSanitizerCore.hasUnredactedAuthHeader(surface) { return "unredacted Bearer/Basic auth detected" }
        if FlxFeedbackSanitizerCore.hasUnredactedSensitiveKv(surface) { return "unredacted sensitive key-value detected" }
        if FlxFeedbackSanitizerCore.hasUnredactedUserPath(surface) { return "unredacted user home path detected" }
        for term in knownTerms where term.count >= 4 {
            if lower.contains(term.lowercased()) { return "known sensitive term remained in payload" }
        }
        var buf = ""
        for sc in surface.unicodeScalars {
            let sep = CharacterSet.whitespacesAndNewlines.contains(sc)
                || sc.value >= 128
                || "\"',;&".unicodeScalars.contains(sc)
            if sep {
                if !buf.isEmpty {
                    if let err = verifyTokenChain(buf) { return err }
                    buf = ""
                }
            } else {
                buf.unicodeScalars.append(sc)
            }
        }
        if !buf.isEmpty, let err = verifyTokenChain(buf) { return err }
        return nil
    }

    private static func verifyTokenChain(_ rawTok: String) -> String? {
        let trimSet = CharacterSet(charactersIn: "\"',;(){}<>")
        var rest = rawTok.trimmingCharacters(in: trimSet)
        while !rest.isEmpty {
            let dotTrimmed = trimTrailingDots(rest)
            if isStrictPlaceholder(dotTrimmed) { return nil }
            if isWgBase64Key(dotTrimmed) { return "unredacted WireGuard key detected" }
            if let eq = rest.firstIndex(of: "=") {
                if let err = verifyAtomic(String(rest[..<eq])) { return err }
                rest = String(rest[rest.index(after: eq)...])
            } else {
                return verifyAtomic(rest)
            }
        }
        return nil
    }

    private static func verifyAtomic(_ rawSeg: String) -> String? {
        var seg = rawSeg.trimmingCharacters(in: CharacterSet(charactersIn: "\"',;(){}<>"))
        if seg.isEmpty || isStrictPlaceholder(trimTrailingDots(seg)) { return nil }
        if seg.hasPrefix("[REDACTED_"), let close = seg.firstIndex(of: "]") {
            let head = String(seg[...close])
            if isStrictPlaceholder(head) {
                seg = String(seg[seg.index(after: close)...])
            }
        }
        if seg.isEmpty { return nil }
        if isNonLoopbackIpv6(seg) { return "unredacted IPv6 detected" }
        let tok = seg.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if tok.isEmpty { return nil }
        let clean = trimTrailingDots(tok)
        if isNonLoopbackIpv4(tok) || isNonLoopbackIpv6(tok) { return "unredacted IP or CIDR detected" }
        if isNonLoopbackHostPort(tok) || isBareNonLoopbackHostname(tok) { return "unredacted hostname detected" }
        if hasSecretTokenPrefix(clean) || isWgBase64Key(clean) || isJwtToken(clean) || isUuidToken(clean) {
            return "unredacted key, UUID, or secret token detected"
        }
        return nil
    }

    static func hasSecretTokenPrefix(_ tok: String) -> Bool {
        secretTokenPrefixes.contains { tok.hasPrefix($0) && tok.count >= $0.count + 6 }
    }

    static func isWgBase64Key(_ tok: String) -> Bool {
        let b = Array(tok.utf8)
        if b.count == 44 && b[43] == 61 {
            return b[0..<43].allSatisfy(isB64UrlByte)
        }
        if b.count == 43 && b.allSatisfy(isB64UrlByte) {
            let hasDashUnder = b.contains { $0 == 45 || $0 == 95 }
            if !hasDashUnder { return true }
            let hasUpper = b.contains { $0 >= 65 && $0 <= 90 }
            let hasLower = b.contains { $0 >= 97 && $0 <= 122 }
            return hasUpper && hasLower
        }
        return false
    }

    private static func isB64UrlByte(_ c: UInt8) -> Bool {
        (c >= 65 && c <= 90) || (c >= 97 && c <= 122) || (c >= 48 && c <= 57)
            || c == 43 || c == 47 || c == 45 || c == 95
    }

    static func isJwtToken(_ tok: String) -> Bool {
        guard tok.hasPrefix("eyJ"), tok.count >= 30 else { return false }
        let parts = tok.split(separator: ".", omittingEmptySubsequences: false)
        return parts.count == 3 && parts[0].count >= 10 && parts[1].count >= 10 && parts[2].count >= 6
    }

    static func isUuidToken(_ tok: String) -> Bool {
        let b = Array(tok.utf8)
        guard b.count == 36, b[8] == 45, b[13] == 45, b[18] == 45, b[23] == 45 else { return false }
        for (idx, c) in b.enumerated() where idx != 8 && idx != 13 && idx != 18 && idx != 23 {
            if !isHexByte(c) { return false }
        }
        return true
    }

    static func isNonLoopbackIpv4(_ tok: String) -> Bool {
        let base: String
        if let slash = tok.firstIndex(of: "/") {
            let mask = trimTrailingDots(String(tok[tok.index(after: slash)...]))
            guard let pfx = UInt8(mask), pfx <= 32 else { return false }
            base = String(tok[..<slash])
        } else if let colon = tok.firstIndex(of: ":") {
            base = String(tok[..<colon])
        } else {
            base = tok
        }
        let host = trimTrailingDots(base)
        let parts = host.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 4 else { return false }
        var octs: [UInt8] = []
        for p in parts {
            guard !p.isEmpty, p.allSatisfy({ $0.isASCII && $0.isNumber }), let v = UInt8(p) else { return false }
            octs.append(v)
        }
        if octs[0] == 127 { return false }
        return !(octs[0] == 0 && octs[1] == 0 && octs[2] == 0 && octs[3] == 0)
    }

    static func isNonLoopbackIpv6(_ tok: String) -> Bool {
        var cand: String
        if tok.hasPrefix("[") {
            let inner = tok.dropFirst()
            guard let close = inner.firstIndex(of: "]") else { return false }
            cand = String(inner[..<close])
        } else if let slash = tok.firstIndex(of: "/") {
            let mask = trimTrailingDots(String(tok[tok.index(after: slash)...]))
            guard let pfx = UInt8(mask), pfx <= 128 else { return false }
            cand = String(tok[..<slash])
        } else {
            cand = tok
        }
        if let zone = cand.firstIndex(of: "%") { cand = String(cand[..<zone]) }
        cand = trimTrailingDots(cand)
        guard cand.contains(":"), let bytes = parseIpv6Bytes(cand) else { return false }
        let isZero = bytes.allSatisfy { $0 == 0 }
        let isLoopback = bytes[0..<15].allSatisfy { $0 == 0 } && bytes[15] == 1
        return !isZero && !isLoopback
    }

    private static func parseIpv6Bytes(_ s: String) -> [UInt8]? {
        var addr = in6_addr()
        let ok = s.withCString { inet_pton(AF_INET6, $0, &addr) }
        guard ok == 1 else { return nil }
        return withUnsafeBytes(of: &addr) { Array($0) }
    }

    static func isNonLoopbackHostPort(_ tok: String) -> Bool {
        guard let colon = tok.lastIndex(of: ":") else { return false }
        let portStr = trimTrailingDots(String(tok[tok.index(after: colon)...]))
        guard let port = UInt16(portStr), port > 0 else { return false }
        let host = trimTrailingDots(String(tok[..<colon]))
        let low = host.lowercased()
        if host.isEmpty || low == "localhost" || host == "127.0.0.1" { return false }
        let tld = host.split(separator: ".").last.map { String($0).lowercased() } ?? ""
        if safeFileExts.contains(tld) { return false }
        return isValidHostnameLabels(host)
    }

    static func isBareNonLoopbackHostname(_ tok: String) -> Bool {
        let host = trimTrailingDots(tok)
        if host.count < 4 || host.count > 253 || host.lowercased() == "localhost" { return false }
        guard isValidHostnameLabels(host) else { return false }
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        let tld = labels.last.map { String($0).lowercased() } ?? ""
        if safeFileExts.contains(tld) { return false }
        if commonTlds.contains(tld) { return true }
        return labels.count >= 3 && (2...12).contains(tld.count) && tld.unicodeScalars.allSatisfy(FlxFeedbackSanitizerCore.isAsciiAlpha)
    }

    private static func isValidHostnameLabels(_ host: String) -> Bool {
        guard host.contains("."), host.unicodeScalars.contains(where: FlxFeedbackSanitizerCore.isAsciiAlpha) else { return false }
        let labels = host.split(separator: ".", omittingEmptySubsequences: false)
        guard labels.count >= 2 else { return false }
        for lbl in labels {
            let scs = Array(lbl.unicodeScalars)
            guard !scs.isEmpty, scs.count <= 63 else { return false }
            guard FlxFeedbackSanitizerCore.isAsciiAlnum(scs[0]),
                  FlxFeedbackSanitizerCore.isAsciiAlnum(scs[scs.count - 1]) else { return false }
            guard scs.allSatisfy({ FlxFeedbackSanitizerCore.isAsciiAlnum($0) || $0 == "-" }) else { return false }
        }
        let last = labels.last!
        return last.count >= 2 && last.unicodeScalars.allSatisfy(FlxFeedbackSanitizerCore.isAsciiAlpha)
    }

    private static func trimTrailingDots(_ s: String) -> String {
        var r = s
        while r.hasSuffix(".") { r.removeLast() }
        return r
    }

    private static func isHexByte(_ c: UInt8) -> Bool {
        (c >= 48 && c <= 57) || (c >= 97 && c <= 102) || (c >= 65 && c <= 70)
    }
}
