// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import Foundation

/// Lightweight descriptor for an installed macOS `.app` bundle.
struct InstalledAppInfo: Identifiable, Hashable, Sendable {
    let name: String
    let bundleId: String?
    let appPath: String

    var id: String { appPath }

    /// Canonical identifier sent to `rules.set` (`app_process.name_or_bundle`).
    var matchIdentifier: String {
        if let bundleId, !bundleId.isEmpty {
            return bundleId
        }
        return name
    }

    func toDroppedDraft(includeChildren: Bool = true) -> DroppedAppDraft {
        DroppedAppDraft(
            displayName: name,
            matchIdentifier: matchIdentifier,
            bundleId: bundleId,
            appPath: appPath,
            includeChildren: includeChildren
        )
    }
}

/// Fast local macOS `.app` bundle inspector & `/Applications` scanner (zero shell subprocesses).
enum InstalledAppsScanner {
    /// Inspect any `.app` bundle URL (e.g. from drag-and-drop or `/Applications`).
    static func inspectAppBundle(at url: URL) -> InstalledAppInfo? {
        let standardized = url.standardizedFileURL
        guard standardized.pathExtension.lowercased() == "app" else { return nil }
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: standardized.path, isDirectory: &isDir),
              isDir.boolValue else {
            return nil
        }
        let bundle = Bundle(url: standardized)
        let rawName = (bundle?.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String)
            ?? (bundle?.object(forInfoDictionaryKey: "CFBundleName") as? String)
            ?? standardized.deletingPathExtension().lastPathComponent
        let cleanName = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
        let finalName = cleanName.isEmpty
            ? standardized.deletingPathExtension().lastPathComponent
            : cleanName
        let bundleId = bundle?.bundleIdentifier?.trimmingCharacters(in: .whitespacesAndNewlines)
        return InstalledAppInfo(
            name: finalName,
            bundleId: (bundleId?.isEmpty == false) ? bundleId : nil,
            appPath: standardized.path
        )
    }

    /// Lightweight 1-level scan of standard macOS Applications folders.
    static func scanInstalledApps() -> [InstalledAppInfo] {
        let fm = FileManager.default
        let homeApps = fm.homeDirectoryForCurrentUser.appendingPathComponent("Applications")
        let roots = [
            URL(fileURLWithPath: "/Applications", isDirectory: true),
            homeApps,
            URL(fileURLWithPath: "/System/Applications", isDirectory: true)
        ]

        var seenKeys = Set<String>()
        var results: [InstalledAppInfo] = []

        for root in roots {
            guard let items = try? fm.contentsOfDirectory(
                at: root,
                includingPropertiesForKeys: [.isDirectoryKey],
                options: [.skipsHiddenFiles]
            ) else {
                continue
            }
            for item in items where item.pathExtension.lowercased() == "app" {
                guard let info = inspectAppBundle(at: item) else { continue }
                let dedupKey = (info.bundleId ?? info.name).lowercased()
                if seenKeys.insert(dedupKey).inserted {
                    results.append(info)
                }
            }
        }

        return results.sorted {
            $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending
        }
    }

    /// Resolve a crisp native macOS icon for a known `.app` path.
    static func icon(forAppPath path: String) -> NSImage {
        let image = NSWorkspace.shared.icon(forFile: path)
        image.size = NSSize(width: 18, height: 18)
        return image
    }

    /// Best-effort lookup of a real macOS app icon from a bundle ID or app name.
    static func icon(forAppIdentifier identifier: String) -> NSImage? {
        let trimmed = identifier.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if let appURL = NSWorkspace.shared.urlForApplication(withBundleIdentifier: trimmed) {
            return icon(forAppPath: appURL.path)
        }
        let directPath = "/Applications/\(trimmed).app"
        if FileManager.default.fileExists(atPath: directPath) {
            return icon(forAppPath: directPath)
        }
        return nil
    }
}
