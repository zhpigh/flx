// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import Foundation

/// Lightweight descriptor for an installed macOS `.app` bundle.
struct InstalledAppInfo: Identifiable, Hashable, Sendable {
    let name: String
    let executableName: String
    let bundleId: String?
    let appPath: String

    var id: String { appPath }

    /// Canonical process executable name sent to `rules.set` (`app_process.name_or_bundle`),
    /// matching `MacOsProcessResolver`'s `CFBundleExecutable` / process name resolution.
    var matchIdentifier: String { executableName }

    init(
        name: String,
        executableName: String,
        bundleId: String? = nil,
        appPath: String
    ) {
        self.name = name
        self.executableName = executableName
        self.bundleId = bundleId
        self.appPath = appPath
    }

    init(metadata: AppBundleMetadata) {
        self.name = metadata.displayName
        self.executableName = metadata.executableName
        self.bundleId = metadata.bundleId
        self.appPath = metadata.appPath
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

/// Fast local macOS `.app` bundle inspector & `/Applications` scanner with in-memory icon caching.
enum InstalledAppsScanner {
    private final class IconCacheBox: @unchecked Sendable {
        let lock = NSLock()
        var byPath: [String: NSImage] = [:]
        var byIdentifier: [String: NSImage] = [:]
        var missingIdentifiers: Set<String> = []
    }

    private static let iconCache = IconCacheBox()

    /// Inspect any `.app` bundle URL (e.g. from drag-and-drop or `/Applications`).
    static func inspectAppBundle(at url: URL) -> InstalledAppInfo? {
        guard let meta = AppBundleInspector.inspectAppBundle(at: url) else { return nil }
        return InstalledAppInfo(metadata: meta)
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
                autoreleasepool {
                    guard let info = inspectAppBundle(at: item) else { return }
                    let dedupKey = (info.bundleId ?? info.executableName).lowercased()
                    if seenKeys.insert(dedupKey).inserted {
                        results.append(info)
                    }
                }
            }
        }

        if results.count > 1 {
            for i in 1..<results.count {
                var j = i
                while j > 0 && results[j].name.localizedCaseInsensitiveCompare(results[j - 1].name) == .orderedAscending {
                    results.swapAt(j, j - 1); j -= 1
                }
            }
        }
        return results
    }

    /// Resolve a cached crisp native macOS icon for a known `.app` path.
    static func icon(forAppPath path: String) -> NSImage {
        iconCache.lock.lock()
        if let cached = iconCache.byPath[path] {
            iconCache.lock.unlock()
            return cached
        }
        iconCache.lock.unlock()

        let image = NSWorkspace.shared.icon(forFile: path)
        image.size = NSSize(width: 18, height: 18)

        iconCache.lock.lock()
        iconCache.byPath[path] = image
        iconCache.lock.unlock()
        return image
    }

    /// Cached best-effort lookup of a real macOS app icon from an executable name, app name, or bundle ID.
    static func icon(forAppIdentifier identifier: String) -> NSImage? {
        let trimmed = identifier.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let key = trimmed.lowercased()

        iconCache.lock.lock()
        if let cached = iconCache.byIdentifier[key] {
            iconCache.lock.unlock()
            return cached
        }
        if iconCache.missingIdentifiers.contains(key) {
            iconCache.lock.unlock()
            return nil
        }
        iconCache.lock.unlock()

        let resolved: NSImage? = resolveIconUncached(for: trimmed)

        iconCache.lock.lock()
        if let resolved {
            iconCache.byIdentifier[key] = resolved
        } else {
            iconCache.missingIdentifiers.insert(key)
        }
        iconCache.lock.unlock()
        return resolved
    }

    private static func resolveIconUncached(for identifier: String) -> NSImage? {
        if let appURL = NSWorkspace.shared.urlForApplication(withBundleIdentifier: identifier) {
            return icon(forAppPath: appURL.path)
        }
        let fm = FileManager.default
        let homeApps = fm.homeDirectoryForCurrentUser.appendingPathComponent("Applications")
        let candidates = [
            "/Applications/\(identifier).app",
            "/System/Applications/\(identifier).app",
            homeApps.appendingPathComponent("\(identifier).app").path
        ]
        for path in candidates where fm.fileExists(atPath: path) {
            return icon(forAppPath: path)
        }
        for app in scanInstalledApps() where app.name.caseInsensitiveCompare(identifier) == .orderedSame || app.executableName.caseInsensitiveCompare(identifier) == .orderedSame {
            return icon(forAppPath: app.appPath)
        }
        return nil
    }
}
