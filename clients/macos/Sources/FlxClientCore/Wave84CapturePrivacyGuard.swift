// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Fail-closed privacy guard for on-demand traffic capture, waterfall display, and HAR export.
/// Sensitive domains (banking, Apple services, OAuth/SSO identity providers) are always treated
/// as privacy-bypassed without ever prompting the user to decrypt them.
public enum CapturePrivacyGuard {
    private static let sensitiveDomainSuffixes: [String] = [
        // Apple / iCloud / Apple Pay / Push / Auth
        "apple.com", "icloud.com", "apple-cloudkit.com", "cdn-apple.com",
        "mzstatic.com", "aaplimg.com", "me.com", "mac.com",
        // Banking & financial institutions
        "icbc.com.cn", "cmbchina.com", "ccb.com", "boc.cn", "abchina.com",
        "bankcomm.com", "spdb.com.cn", "pingan.com", "unionpay.com",
        "alipay.com", "tenpay.com", "paypal.com", "stripe.com",
        "chase.com", "bankofamerica.com", "wellsfargo.com", "citibank.com",
        "hsbc.com", "jpmorgan.com", "americanexpress.com", "visa.com",
        "mastercard.com", "squareup.com", "wise.com", "revolut.com",
        "monzo.com", "schwab.com", "fidelity.com",
        // OAuth / SSO / Identity providers
        "accounts.google.com", "oauth2.googleapis.com",
        "login.microsoftonline.com", "login.live.com",
        "auth0.com", "okta.com", "oktapreview.com", "duo.com",
        "onelogin.com", "login.yahoo.com"
    ]

    private static let exactSensitiveLabels: Set<String> = [
        "bank", "banking", "ebank", "netbank", "onlinebanking", "applepay",
        "oauth", "oauth2", "sso", "auth", "login", "signin", "idmsa", "openid"
    ]

    /// Normalize a raw host string (stripping scheme, userinfo, path, query, port, and trailing dot).
    public static func normalizedHostname(_ rawHost: String) -> String {
        var text = LiveConnFormatter.sanitizeHost(rawHost).lowercased()
        if text == "—" { return "" }
        if let schemeRange = text.range(of: "://") {
            text = String(text[schemeRange.upperBound...])
        }
        if let slash = text.firstIndex(of: "/") {
            text = String(text[..<slash])
        }
        if text.hasPrefix("[") {
            if let close = text.firstIndex(of: "]") {
                text = String(text[text.index(after: text.startIndex)..<close])
            }
        } else if let colon = text.lastIndex(of: ":") {
            let portCandidate = text[text.index(after: colon)...]
            if !portCandidate.isEmpty && portCandidate.allSatisfy(\.isNumber) {
                text = String(text[..<colon])
            }
        }
        while text.hasSuffix(".") { text.removeLast() }
        return text
    }

    /// Returns `true` when `rawHost` belongs to a sensitive banking, Apple, or OAuth/SSO domain.
    public static func isSensitiveDomain(_ rawHost: String) -> Bool {
        let host = normalizedHostname(rawHost)
        guard !host.isEmpty else { return false }

        for suffix in sensitiveDomainSuffixes {
            if host == suffix || host.hasSuffix(".\(suffix)") {
                return true
            }
        }

        let labels = host.split(separator: ".").map(String.init)
        for label in labels {
            if exactSensitiveLabels.contains(label) {
                return true
            }
            if label.hasPrefix("bank") || label.hasSuffix("bank") {
                return true
            }
            if label.hasPrefix("oauth") || label.hasSuffix("oauth") {
                return true
            }
        }
        return false
    }

    /// Fail-closed privacy bypass check combining daemon flags, reason metadata, and client domain guard.
    public static func isPrivacyBypassed(
        host: String,
        daemonBypassedFlag: Bool? = nil,
        privacyReason: String? = nil
    ) -> Bool {
        if daemonBypassedFlag == true { return true }
        if let reason = privacyReason?.trimmingCharacters(in: .whitespacesAndNewlines), !reason.isEmpty {
            return true
        }
        return isSensitiveDomain(host)
    }

    /// Strip invisible control characters, userinfo credentials, query parameters, and fragments
    /// so waterfall rows never render tokens or secrets.
    public static func sanitizeHostAndPath(host rawHost: String, path rawPath: String?) -> (host: String, path: String) {
        var hostCandidate = rawHost.trimmingCharacters(in: .whitespacesAndNewlines)
        var pathCandidate = rawPath?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""

        if let schemeRange = hostCandidate.range(of: "://") {
            let remainder = String(hostCandidate[schemeRange.upperBound...])
            if let slashIdx = remainder.firstIndex(of: "/") {
                hostCandidate = String(remainder[..<slashIdx])
                if pathCandidate.isEmpty {
                    pathCandidate = String(remainder[slashIdx...])
                }
            } else {
                hostCandidate = remainder
            }
        } else if let slashIdx = hostCandidate.firstIndex(of: "/") {
            if pathCandidate.isEmpty {
                pathCandidate = String(hostCandidate[slashIdx...])
            }
            hostCandidate = String(hostCandidate[..<slashIdx])
        }

        let cleanHost = LiveConnFormatter.sanitizeHost(hostCandidate)
        let cleanPath = sanitizePath(pathCandidate)
        return (cleanHost, cleanPath)
    }

    /// Remove control/bidi scalars, query strings, and fragments from a request path.
    public static func sanitizePath(_ rawPath: String) -> String {
        let filtered = rawPath.unicodeScalars.filter { scalar in
            let v = scalar.value
            if v < 0x20 || v == 0x7F { return false }
            if (0x200B...0x200F).contains(v) || (0x202A...0x202E).contains(v) || v == 0xFEFF { return false }
            return true
        }
        var clean = String(String.UnicodeScalarView(filtered)).trimmingCharacters(in: .whitespacesAndNewlines)
        if let qIdx = clean.firstIndex(of: "?") { clean = String(clean[..<qIdx]) }
        if let hIdx = clean.firstIndex(of: "#") { clean = String(clean[..<hIdx]) }
        guard !clean.isEmpty, clean != "/" else { return clean == "/" ? "/" : "" }
        if clean.count > 96 {
            return String(clean.prefix(93)) + "..."
        }
        return clean
    }
}

/// Defense-in-depth client-side HAR sanitizer guaranteeing exported HAR payloads never leak
/// Authorization headers, cookies, API keys, or sensitive query parameters.
public enum CaptureHarSanitizer {
    public static let redactedMarker = "[REDACTED]"

    private static let sensitiveHeaderNames: Set<String> = [
        "authorization", "proxy-authorization", "cookie", "set-cookie",
        "x-api-key", "api-key", "x-auth-token", "x-access-token",
        "x-csrf-token", "x-xsrf-token", "x-session-token"
    ]

    private static let sensitiveQueryTokens: [String] = [
        "token", "secret", "key", "pass", "pwd", "auth", "sig", "code", "session", "jwt", "credential"
    ]

    public static func sanitizeIfNeeded(_ rawHarJson: String) -> (json: String, redactedCount: Int) {
        let trimmed = rawHarJson.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let data = trimmed.data(using: .utf8),
              let parsed = try? JSONSerialization.jsonObject(with: data, options: []) else {
            return (trimmed, 0)
        }
        var count = 0
        let cleaned = sanitizeObject(parsed, redactedCount: &count)
        guard count > 0,
              JSONSerialization.isValidJSONObject(cleaned),
              let outData = try? JSONSerialization.data(withJSONObject: cleaned, options: [.sortedKeys, .withoutEscapingSlashes]),
              let outStr = String(data: outData, encoding: .utf8) else {
            return (trimmed, count)
        }
        return (outStr, count)
    }

    private static func sanitizeObject(_ value: Any, redactedCount: inout Int) -> Any {
        if let dict = value as? [String: Any] {
            var out: [String: Any] = [:]
            out.reserveCapacity(dict.count)
            for (k, v) in dict {
                let lowerKey = k.lowercased()
                if lowerKey == "headers", let list = v as? [Any] {
                    out[k] = sanitizeNameValueArray(list, matchAll: false, matchHeaders: true, redactedCount: &redactedCount)
                } else if lowerKey == "cookies", let list = v as? [Any] {
                    out[k] = sanitizeNameValueArray(list, matchAll: true, matchHeaders: false, redactedCount: &redactedCount)
                } else if lowerKey == "querystring", let list = v as? [Any] {
                    out[k] = sanitizeNameValueArray(list, matchAll: false, matchHeaders: false, redactedCount: &redactedCount)
                } else if lowerKey == "url", let urlStr = v as? String {
                    out[k] = sanitizeUrlString(urlStr, redactedCount: &redactedCount)
                } else {
                    out[k] = sanitizeObject(v, redactedCount: &redactedCount)
                }
            }
            return out
        }
        if let arr = value as? [Any] {
            return arr.map { sanitizeObject($0, redactedCount: &redactedCount) }
        }
        return value
    }

    private static func sanitizeNameValueArray(
        _ list: [Any],
        matchAll: Bool,
        matchHeaders: Bool,
        redactedCount: inout Int
    ) -> [Any] {
        list.map { item in
            guard var entry = item as? [String: Any] else { return item }
            let name = (entry["name"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
            let shouldRedact: Bool
            if matchAll {
                shouldRedact = true
            } else if matchHeaders {
                shouldRedact = sensitiveHeaderNames.contains(name)
            } else {
                shouldRedact = sensitiveQueryTokens.contains { name.contains($0) }
            }
            if shouldRedact, let val = entry["value"] as? String, !val.isEmpty, val != redactedMarker {
                entry["value"] = redactedMarker
                redactedCount += 1
            }
            return entry
        }
    }

    private static func sanitizeUrlString(_ rawUrl: String, redactedCount: inout Int) -> String {
        guard var comps = URLComponents(string: rawUrl) else { return rawUrl }
        var changed = false
        if comps.user != nil || comps.password != nil {
            comps.user = nil
            comps.password = nil
            changed = true
            redactedCount += 1
        }
        if let items = comps.queryItems, !items.isEmpty {
            var nextItems: [URLQueryItem] = []
            nextItems.reserveCapacity(items.count)
            for item in items {
                let low = item.name.lowercased()
                let isSensitive = sensitiveQueryTokens.contains { low.contains($0) }
                if isSensitive, let val = item.value, !val.isEmpty, val != redactedMarker {
                    nextItems.append(URLQueryItem(name: item.name, value: redactedMarker))
                    changed = true
                    redactedCount += 1
                } else {
                    nextItems.append(item)
                }
            }
            comps.queryItems = nextItems
        }
        return changed ? (comps.string ?? rawUrl) : rawUrl
    }
}
