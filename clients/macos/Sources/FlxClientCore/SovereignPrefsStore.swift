// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

/// Canonical per-app preferences model for `sovereign.prefs.v1` (`~/.config/sovereign/apps/flx/config.json`).
public struct SovereignPrefs: Equatable, Sendable {
    public static let schemaVersion = "sovereign.prefs.v1"
    public static let `default` = SovereignPrefs(schema: schemaVersion, language: "system", theme: "system", updatedAtMs: 0)

    public var schema: String
    public var language: String
    public var theme: String
    public var updatedAtMs: Int64

    public init(schema: String = SovereignPrefs.schemaVersion, language: String = "system", theme: String = "system", updatedAtMs: Int64 = 0) {
        self.schema = schema.isEmpty ? Self.schemaVersion : schema
        self.language = Self.normalizeLanguage(language)
        self.theme = Self.normalizeTheme(theme)
        self.updatedAtMs = updatedAtMs
    }

    public var themePreference: ThemePreference { ThemePreference.fromLegacyRawValue(theme) ?? .system }

    public static func normalizeLanguage(_ raw: String) -> String {
        let trimmed = _flxTrim(raw)
        if trimmed.isEmpty || trimmed.caseInsensitiveCompare("system") == .orderedSame { return "system" }
        return BCP47Resolver.canonicalize(trimmed) ?? "system"
    }

    /// Maps normalized BCP-47 language codes to `sovereign-config-core` `general.language` enum tags.
    public static func icebergLanguageCode(_ raw: String) -> String {
        switch normalizeLanguage(raw) {
        case "zh-Hans", "zh": return "zh-CN"
        case "zh-Hant": return "zh-TW"
        case let other: return other
        }
    }

    public static func normalizeTheme(_ raw: String) -> String {
        (ThemePreference.fromLegacyRawValue(raw) ?? .system).rawValue
    }

    fileprivate static func fromDict(_ d: [String: Any]) -> SovereignPrefs {
        let values = d["values"] as? [String: Any]
        return SovereignPrefs(
            schema: (d["schema"] as? String) ?? schemaVersion,
            language: (values?["general.language"] as? String) ?? (d["language"] as? String) ?? "system",
            theme: (values?["general.theme"] as? String) ?? (d["theme"] as? String) ?? "system",
            updatedAtMs: (d["updated_at_ms"] as? NSNumber)?.int64Value ?? 0
        )
    }

    fileprivate static func mergeFields(
        into diskDict: [String: Any]?,
        appId: String,
        schema: String,
        language: String,
        theme: String,
        updatedAtMs: Int64
    ) -> [String: Any] {
        var dict = diskDict ?? [:]
        if dict["schema"] == nil { dict["schema"] = schema }
        if dict["app"] == nil { dict["app"] = appId }
        dict["language"] = language
        dict["theme"] = theme
        dict["updated_at_ms"] = updatedAtMs
        var values = (dict["values"] as? [String: Any]) ?? [:]
        values["general.language"] = icebergLanguageCode(language)
        values["general.theme"] = theme
        dict["values"] = values
        return dict
    }
}

/// Thin per-app physically isolated `sovereign.prefs.v1` bridge (`~/.config/sovereign/apps/flx/config.json`, `0600`).
/// Never auto-reads or writes shared `prefs.json` or sibling app configs unless `syncToOtherApps` is explicitly called.
public final class SovereignPrefsStore: @unchecked Sendable {
    public static let maxFileBytes: Int = SovereignJsonFileChannel.maxFileBytes
    public static let appId: String = "flx"
    public static var defaultSovereignRootURL: URL { SovereignJsonFileChannel.defaultSovereignRootURL }
    public static var defaultFileURL: URL {
        defaultSovereignRootURL.appendingPathComponent("apps/\(appId)/config.json", isDirectory: false)
    }

    private let backing: SovereignSyncedStore<SovereignPrefs>

    public var fileURL: URL { backing.channel.fileURL }
    public var directoryURL: URL { backing.channel.directoryURL }
    public var current: SovereignPrefs { backing.current }
    public var hasLoadedFile: Bool { backing.hasLoadedFile }

    public init(fileURL: URL = SovereignPrefsStore.defaultFileURL) {
        let prefix = fileURL.lastPathComponent.isEmpty ? "config.json" : fileURL.lastPathComponent
        self.backing = SovereignSyncedStore(
            fileURL: fileURL,
            queueLabel: "dev.flx.sovereign.prefs.watch",
            tmpPrefix: prefix,
            defaultValue: .default,
            decode: SovereignPrefs.fromDict,
            shouldNotify: { prev, next in prev.language != next.language || prev.theme != next.theme }
        )
    }

    public func setOnExternalChange(_ handler: (@MainActor (SovereignPrefs) -> Void)?) { backing.setOnExternalChange(handler) }
    @discardableResult public func reloadNow() -> SovereignPrefs { backing.reloadNow() }
    public func startWatching() { backing.channel.startWatching() }
    public func stopWatching() { backing.channel.stopWatching() }
    internal func dispatchOnWatchQueueForTest(_ body: @escaping () -> Void) { backing.channel.dispatchOnWatchQueueForTest(body) }

    @discardableResult
    public func write(
        language: String? = nil,
        theme: ThemePreference? = nil,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) -> Bool {
        backing.atomicUpdate { diskDict, base in
            let diskPrefs = diskDict.map(SovereignPrefs.fromDict)
            let next = SovereignPrefs(
                schema: (diskDict?["schema"] as? String) ?? SovereignPrefs.schemaVersion,
                language: language ?? diskPrefs?.language ?? base.language,
                theme: theme?.rawValue ?? diskPrefs?.theme ?? base.theme,
                updatedAtMs: nowMs
            )
            let out = SovereignPrefs.mergeFields(
                into: diskDict, appId: Self.appId, schema: next.schema,
                language: next.language, theme: next.theme, updatedAtMs: next.updatedAtMs
            )
            return (next, out)
        }
    }

    /// Explicit user-triggered sync of current `language` & `theme` into ALREADY-EXISTING
    /// `apps/<sibling>/config.json` directories. Preserves sibling unknown fields and never writes `prefs.json`.
    @discardableResult
    public func syncToOtherApps(
        appsDirectory: URL? = nil,
        currentAppId: String = SovereignPrefsStore.appId,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) -> [String] {
        let appsDir = appsDirectory ?? directoryURL.deletingLastPathComponent()
        var rootSt = stat()
        guard Darwin.lstat(appsDir.path, &rootSt) == 0, (rootSt.st_mode & S_IFMT) == S_IFDIR,
              let entries = try? FileManager.default.contentsOfDirectory(atPath: appsDir.path) else { return [] }
        let snap = current
        var synced: [String] = []
        for name in entries.sorted() where !name.isEmpty && !name.hasPrefix(".") && name != currentAppId {
            let siblingDir = appsDir.appendingPathComponent(name, isDirectory: true)
            var st = stat()
            guard Darwin.lstat(siblingDir.path, &st) == 0, (st.st_mode & S_IFMT) == S_IFDIR else { continue }
            let ch = SovereignJsonFileChannel(
                fileURL: siblingDir.appendingPathComponent("config.json", isDirectory: false),
                queueLabel: "dev.flx.sovereign.sync.\(name)",
                tmpPrefix: "config.json"
            )
            if ch.atomicWrite(mutate: {
                SovereignPrefs.mergeFields(
                    into: $0, appId: name, schema: SovereignPrefs.schemaVersion,
                    language: snap.language, theme: snap.theme, updatedAtMs: nowMs
                )
            }) { synced.append(name) }
        }
        return synced
    }
}
