// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Classified result of normalizing & unwrapping user-pasted subscription/node input.
public enum PreparedSubscriptionInput: FlxTestEquatable {
    case empty
    case subscriptionUrl(url: String, groupHint: String?, unwrappedFromDeepLink: Bool)
    case rawPayload(payload: String, unwrappedFromDeepLink: Bool)
    case invalidDeepLink
}

/// Wave 83B local deep-link unwrapper & desensitized import summary helper.
/// Supports zero-friction pasting of:
/// - `clash://install-config?url=...` (including `clashx://` and `clash-verge://`)
/// - `shadowrocket://add/sub://...` (and `shadowrocket://add/<url-or-node-uri>`)
/// - `sub://<base64>` (standard or URL-safe Base64, with optional `#remark` / `?remarks=`)
/// All malformed or non-HTTP(S) deep-link targets fail closed to `.invalidDeepLink` without leaking secrets.
public enum SubscriptionImportHelper {
    private static let clashDeepLinkSchemes: Set<String> = ["clash", "clashx", "clash-verge"]
    private static let supportedNodeUriPrefixes: [String] = [
        "vless://", "vmess://", "ss://", "ssr://", "trojan://",
        "hy2://", "hysteria2://", "tuic://", "anytls://", "wg://", "wireguard://",
        "socks://", "socks5://"
    ]

    /// Strip leading/trailing whitespace, newlines, BOM, and zero-width invisible characters.
    public static func normalizePastedText(_ raw: String) -> String {
        let trimSet = CharacterSet.whitespacesAndNewlines
            .union(CharacterSet(charactersIn: "\u{FEFF}\u{200B}\u{200C}\u{200D}\u{2060}"))
        return raw.trimmingCharacters(in: trimSet)
    }

    /// Returns `true` if `raw` begins with a recognized third-party subscription deep-link scheme.
    public static func isRecognizedDeepLink(_ raw: String) -> Bool {
        let lower = normalizePastedText(raw).lowercased()
        if lower.hasPrefix("sub://") || lower.hasPrefix("shadowrocket://") {
            return true
        }
        return clashDeepLinkSchemes.contains { lower.hasPrefix("\($0)://") }
    }

    /// Normalize pasted input and locally unwrap recognized subscription deep links.
    public static func prepareInput(_ raw: String) -> PreparedSubscriptionInput {
        let cleaned = normalizePastedText(raw)
        guard !cleaned.isEmpty else { return .empty }

        let lower = cleaned.lowercased()
        if clashDeepLinkSchemes.contains(where: { lower.hasPrefix("\($0)://") }) {
            return unwrapClashDeepLink(cleaned)
        }
        if lower.hasPrefix("shadowrocket://") {
            return unwrapShadowrocketDeepLink(cleaned)
        }
        if lower.hasPrefix("sub://") {
            return unwrapSubScheme(cleaned)
        }
        if TrafficFormatter.isSubscriptionUrl(cleaned) {
            return .subscriptionUrl(url: cleaned, groupHint: nil, unwrappedFromDeepLink: false)
        }
        return .rawPayload(payload: cleaned, unwrappedFromDeepLink: false)
    }

    /// Compute the effective count of skipped/invalid entries from daemon counts & warnings.
    public static func effectiveSkippedCount(skippedCount: Int, warningCount: Int) -> Int {
        let safeSkipped = max(0, skippedCount)
        let safeWarnings = max(0, warningCount)
        return safeSkipped > 0 ? safeSkipped : safeWarnings
    }

    /// Build a restrained, strictly desensitized import summary (counts only, never raw URLs/tokens).
    @MainActor
    public static func formatImportSummary(
        importedCount: Int,
        skippedCount: Int,
        warningCount: Int,
        localeStore: GlobalLocaleStore
    ) -> String {
        let imported = max(0, importedCount)
        let skipped = effectiveSkippedCount(skippedCount: skippedCount, warningCount: warningCount)
        if skipped > 0 {
            return localeStore.ui(
                "add.success_with_skipped",
                params: ["imported": "\(imported)", "skipped": "\(skipped)"]
            )
        }
        return localeStore.ui("add.success", params: ["count": "\(imported)"])
    }

    /// Redact any subscription URLs, deep links, userinfo credentials, or secret query tokens from feedback text.
    public static func redactSecrets(in text: String) -> String {
        let trimmed = normalizePastedText(text)
        guard !trimmed.isEmpty else { return "" }
        let patterns: [(String, String)] = [
            (#"(?i)\b(?:https?|clash|clashx|clash-verge|shadowrocket|sub)://[^\s"'<>]+"#, "[redacted-link]"),
            (#"(?i)([?&](?:token|key|secret|auth|password|pass|pwd|sig|access_token)=)[^&\s"'<>]+"#, "$1[redacted]"),
            (#"(?i)([A-Za-z0-9._%+-]+):([^@\s/]+)@"#, "$1:[redacted]@")
        ]
        var output = trimmed
        for (pattern, replacement) in patterns {
            if let regex = try? NSRegularExpression(pattern: pattern) {
                let range = NSRange(output.startIndex..<output.endIndex, in: output)
                output = regex.stringByReplacingMatches(in: output, range: range, withTemplate: replacement)
            }
        }
        return output
    }

    // MARK: - Deep-Link Unwrappers

    private static func unwrapClashDeepLink(_ raw: String) -> PreparedSubscriptionInput {
        guard !raw.contains("\n"), !raw.contains("\r") else { return .invalidDeepLink }
        let rawUrlValue: String?
        let rawNameValue: String?

        if let comps = URLComponents(string: raw),
           let items = comps.queryItems,
           let urlItem = items.first(where: { $0.name.lowercased() == "url" })?.value {
            rawUrlValue = urlItem
            rawNameValue = items.first(where: { $0.name.lowercased() == "name" })?.value
        } else if let qIdx = raw.firstIndex(of: "?") {
            let query = String(raw[raw.index(after: qIdx)...])
            let pairs = parseRawQueryPairs(query)
            rawUrlValue = pairs["url"]
            rawNameValue = pairs["name"]
        } else {
            return .invalidDeepLink
        }

        guard let candidate = rawUrlValue else { return .invalidDeepLink }
        let decodedUrl = decodeCandidateHttpUrl(candidate)
        guard let validUrl = decodedUrl else { return .invalidDeepLink }
        let groupHint = sanitizeGroupHint(rawNameValue)
        return .subscriptionUrl(url: validUrl, groupHint: groupHint, unwrappedFromDeepLink: true)
    }

    private static func unwrapShadowrocketDeepLink(_ raw: String) -> PreparedSubscriptionInput {
        guard !raw.contains("\n"), !raw.contains("\r") else { return .invalidDeepLink }
        let lower = raw.lowercased()
        let prefix = "shadowrocket://add/"
        guard lower.hasPrefix(prefix) else { return .invalidDeepLink }
        let rest = normalizePastedText(String(raw.dropFirst(prefix.count)))
        guard !rest.isEmpty else { return .invalidDeepLink }

        let restLower = rest.lowercased()
        if restLower.hasPrefix("sub://") {
            return unwrapSubScheme(rest)
        }
        if let validHttp = decodeCandidateHttpUrl(rest) {
            return .subscriptionUrl(url: validHttp, groupHint: nil, unwrappedFromDeepLink: true)
        }
        if isRecognizedNodeUri(rest) {
            return .rawPayload(payload: rest, unwrappedFromDeepLink: true)
        }
        if let percentDecoded = rest.removingPercentEncoding.map(normalizePastedText),
           !percentDecoded.isEmpty {
            if percentDecoded.lowercased().hasPrefix("sub://") {
                return unwrapSubScheme(percentDecoded)
            }
            if let validHttp = decodeCandidateHttpUrl(percentDecoded) {
                return .subscriptionUrl(url: validHttp, groupHint: nil, unwrappedFromDeepLink: true)
            }
            if isRecognizedNodeUri(percentDecoded) {
                return .rawPayload(payload: percentDecoded, unwrappedFromDeepLink: true)
            }
        }
        return .invalidDeepLink
    }

    private static func unwrapSubScheme(_ raw: String) -> PreparedSubscriptionInput {
        guard !raw.contains("\n"), !raw.contains("\r") else { return .invalidDeepLink }
        let body = String(raw.dropFirst("sub://".count))
        guard !body.isEmpty else { return .invalidDeepLink }

        var encodedPart = body
        var remarkHint: String?

        if let hashIdx = encodedPart.firstIndex(of: "#") {
            let frag = String(encodedPart[encodedPart.index(after: hashIdx)...])
            remarkHint = sanitizeGroupHint(frag.removingPercentEncoding ?? frag)
            encodedPart = String(encodedPart[..<hashIdx])
        }
        if let qIdx = encodedPart.firstIndex(of: "?") {
            let query = String(encodedPart[encodedPart.index(after: qIdx)...])
            let pairs = parseRawQueryPairs(query)
            if remarkHint == nil {
                remarkHint = sanitizeGroupHint(pairs["remarks"] ?? pairs["remark"] ?? pairs["name"])
            }
            encodedPart = String(encodedPart[..<qIdx])
        }

        let token = normalizePastedText(encodedPart.removingPercentEncoding ?? encodedPart)
        guard !token.isEmpty, let decodedText = decodeFlexibleBase64(token) else {
            return .invalidDeepLink
        }
        let cleanedDecoded = normalizePastedText(decodedText)
        guard !cleanedDecoded.isEmpty else { return .invalidDeepLink }

        if TrafficFormatter.isSubscriptionUrl(cleanedDecoded) {
            return .subscriptionUrl(url: cleanedDecoded, groupHint: remarkHint, unwrappedFromDeepLink: true)
        }
        if isRecognizedNodeUri(cleanedDecoded) {
            return .rawPayload(payload: cleanedDecoded, unwrappedFromDeepLink: true)
        }
        return .invalidDeepLink
    }

    private static func decodeCandidateHttpUrl(_ raw: String) -> String? {
        let first = normalizePastedText(raw)
        if TrafficFormatter.isSubscriptionUrl(first) { return first }
        if let unescaped = first.removingPercentEncoding.map(normalizePastedText),
           TrafficFormatter.isSubscriptionUrl(unescaped) {
            return unescaped
        }
        if let firstOnce = first.removingPercentEncoding,
           let twice = firstOnce.removingPercentEncoding.map(normalizePastedText),
           TrafficFormatter.isSubscriptionUrl(twice) {
            return twice
        }
        return nil
    }

    private static func decodeFlexibleBase64(_ input: String) -> String? {
        var b64 = input
            .replacingOccurrences(of: "-", with: "+")
            .replacingOccurrences(of: "_", with: "/")
            .filter { !$0.isWhitespace && !$0.isNewline }
        guard !b64.isEmpty else { return nil }
        let allowed = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/=")
        guard b64.unicodeScalars.allSatisfy({ allowed.contains($0) }) else { return nil }
        let rem = b64.count % 4
        if rem == 1 { return nil }
        if rem > 0 { b64.append(String(repeating: "=", count: 4 - rem)) }
        guard let data = Data(base64Encoded: b64),
              let str = String(data: data, encoding: .utf8) else {
            return nil
        }
        return str
    }

    private static func isRecognizedNodeUri(_ text: String) -> Bool {
        let lower = text.lowercased()
        return supportedNodeUriPrefixes.contains { lower.hasPrefix($0) }
    }

    private static func parseRawQueryPairs(_ query: String) -> [String: String] {
        var result: [String: String] = [:]
        for part in query.split(separator: "&", omittingEmptySubsequences: true) {
            let pair = part.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            guard pair.count == 2 else { continue }
            let key = String(pair[0]).lowercased()
            let rawVal = String(pair[1]).replacingOccurrences(of: "+", with: " ")
            result[key] = rawVal.removingPercentEncoding ?? rawVal
        }
        return result
    }

    private static func sanitizeGroupHint(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let filtered = raw.unicodeScalars.filter { $0.value >= 0x20 && $0.value != 0x7F }
        let clean = normalizePastedText(String(String.UnicodeScalarView(filtered)))
        guard !clean.isEmpty, clean.count <= 64 else { return clean.isEmpty ? nil : String(clean.prefix(64)) }
        return clean
    }
}
