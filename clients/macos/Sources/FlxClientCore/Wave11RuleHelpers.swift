// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

/// Parsed metadata for a macOS `.app` bundle.
/// `executableName` (`CFBundleExecutable`, falling back to `.app` stem) is sent to
/// `rules.set` (`app_process.name_or_bundle`) to match `MacOsProcessResolver`'s process names,
/// while `displayName` (`CFBundleDisplayName` / `CFBundleName`) is shown to users in the UI.
public struct AppBundleMetadata: Equatable, Hashable, Sendable {
    public let displayName: String
    public let executableName: String
    public let bundleId: String?
    public let appPath: String

    /// Canonical process identifier sent to `rules.set` (`app_process.name_or_bundle`).
    public var matchIdentifier: String { executableName }

    public init(
        displayName: String,
        executableName: String,
        bundleId: String? = nil,
        appPath: String
    ) {
        self.displayName = displayName
        self.executableName = executableName
        self.bundleId = bundleId
        self.appPath = appPath
    }
}

/// Pure Foundation inspector for macOS `.app` bundles (zero AppKit / shell dependencies).
public enum AppBundleInspector {
    public static func inspectAppBundle(at url: URL) -> AppBundleMetadata? {
        let standardized = url.standardizedFileURL
        guard standardized.pathExtension.lowercased() == "app" else { return nil }
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: standardized.path, isDirectory: &isDir),
              isDir.boolValue else {
            return nil
        }

        let stem = standardized.deletingPathExtension().lastPathComponent
        let info = readInfoDictionary(at: standardized)

        let rawDisplay = (info?["CFBundleDisplayName"] as? String)
            ?? (info?["CFBundleName"] as? String)
            ?? stem
        let cleanDisplay = rawDisplay.trimmingCharacters(in: .whitespacesAndNewlines)
        let displayName = cleanDisplay.isEmpty ? stem : cleanDisplay

        let rawExec = (info?["CFBundleExecutable"] as? String) ?? ""
        let cleanExec = rawExec.trimmingCharacters(in: .whitespacesAndNewlines)
        let executableName = cleanExec.isEmpty ? stem : cleanExec

        let rawBundleId = (info?["CFBundleIdentifier"] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let bundleId = (rawBundleId?.isEmpty == false) ? rawBundleId : nil

        return AppBundleMetadata(
            displayName: displayName,
            executableName: executableName,
            bundleId: bundleId,
            appPath: standardized.path
        )
    }

    private static func readInfoDictionary(at appURL: URL) -> [String: Any]? {
        let plistURL = appURL
            .appendingPathComponent("Contents", isDirectory: true)
            .appendingPathComponent("Info.plist")
        if let data = try? Data(contentsOf: plistURL),
           let plist = try? PropertyListSerialization.propertyList(
               from: data,
               options: [],
               format: nil
           ) as? [String: Any] {
            return plist
        }
        return Bundle(url: appURL)?.infoDictionary
    }
}

public extension RuleTargetFormatter {
    /// Parse a user URL, host:port, bare IP (IPv4/IPv6), or CIDR into the exact backend
    /// `UserRuleConditionInput` (`ip_cidr` for IP/CIDR targets, `domain_suffix` for domains).
    static func parseHostOrCidrCondition(from raw: String) -> UserRuleConditionInput? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        // 1. Direct CIDR input (`10.0.0.0/8`, `192.168.1.0/24`, `2001:db8::/32`) without scheme
        if !trimmed.contains("://"),
           let slashIdx = trimmed.firstIndex(of: "/"),
           trimmed.firstIndex(of: "/") == trimmed.lastIndex(of: "/") {
            let ipPart = String(trimmed[..<slashIdx]).trimmingCharacters(in: .whitespaces)
            let prefixPart = String(trimmed[trimmed.index(after: slashIdx)...])
                .trimmingCharacters(in: .whitespaces)
            if let prefix = Int(prefixPart) {
                if isValidIPv4(ipPart), (0...32).contains(prefix) {
                    return .ipCidr(cidr: "\(ipPart)/\(prefix)")
                }
                if isValidIPv6(ipPart), (0...128).contains(prefix) {
                    return .ipCidr(cidr: "\(ipPart.lowercased())/\(prefix)")
                }
            }
        }

        // 2. Strip scheme, path, query, fragment, port, and wildcards
        let host = extractDisplayHost(from: trimmed)
        guard !host.isEmpty else { return nil }

        if isValidIPv4(host) {
            return .ipCidr(cidr: "\(host)/32")
        }
        if isValidIPv6(host) {
            return .ipCidr(cidr: "\(host)/128")
        }
        return .domainSuffix(domain: host)
    }

    /// Clean live preview string for the "Paste Website" input (shows CIDR for IPs or canonical host).
    static func displayTargetPreview(from raw: String) -> String {
        guard let condition = parseHostOrCidrCondition(from: raw) else { return "" }
        switch condition {
        case .ipCidr(let cidr): return cidr
        case .domainSuffix(let domain): return domain
        case .servicePack(let id): return id
        case .appProcess(let name, _): return name
        }
    }

    private static func isValidIPv4(_ host: String) -> Bool {
        var addr = in_addr()
        return host.withCString { inet_pton(AF_INET, $0, &addr) } == 1
    }

    private static func isValidIPv6(_ host: String) -> Bool {
        var addr = in6_addr()
        return host.withCString { inet_pton(AF_INET6, $0, &addr) } == 1
    }
}
