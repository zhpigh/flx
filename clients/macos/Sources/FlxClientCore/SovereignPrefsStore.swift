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
        let lang = (values?["general.language"] as? String) ?? (d["language"] as? String) ?? "system"
        let theme = (values?["general.theme"] as? String) ?? (d["theme"] as? String) ?? "system"
        return SovereignPrefs(
            schema: (d["schema"] as? String) ?? schemaVersion,
            language: lang, theme: theme,
            updatedAtMs: (d["updated_at_ms"] as? NSNumber)?.int64Value ?? 0
        )
    }
}

/// Per-app physically isolated `sovereign.prefs.v1` store (`~/.config/sovereign/apps/flx/config.json`).
/// Never auto-reads or writes shared `prefs.json` or sibling app configs unless `syncToOtherApps` is explicitly called.
public final class SovereignPrefsStore: @unchecked Sendable {
    public static let maxFileBytes: Int = SovereignJsonFileChannel.maxFileBytes
    public static let appId: String = "flx"

    public static var defaultSovereignRootURL: URL {
        let custom = _flxTrim(ProcessInfo.processInfo.environment["SOVEREIGN_CONFIG_DIR"])
        if !custom.isEmpty { return URL(fileURLWithPath: custom, isDirectory: true) }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/sovereign", isDirectory: true)
    }

    public static var defaultFileURL: URL {
        defaultSovereignRootURL.appendingPathComponent("apps/\(appId)/config.json", isDirectory: false)
    }

    public var fileURL: URL { channel.fileURL }
    public var directoryURL: URL { channel.directoryURL }

    private let channel: SovereignJsonFileChannel
    private let lock = NSLock()
    private var state: SovereignPrefs
    private var loadedFromDisk: Bool
    private var externalChangeHandler: (@MainActor (SovereignPrefs) -> Void)?

    public init(fileURL: URL = SovereignPrefsStore.defaultFileURL) {
        let prefix = fileURL.lastPathComponent.isEmpty ? "config.json" : fileURL.lastPathComponent
        let ch = SovereignJsonFileChannel(fileURL: fileURL, queueLabel: "dev.flx.sovereign.prefs.watch", tmpPrefix: prefix)
        self.channel = ch
        if let dict = ch.readNow() {
            self.state = SovereignPrefs.fromDict(dict); self.loadedFromDisk = true
        } else {
            self.state = .default; self.loadedFromDisk = false
        }
        ch.setOnExternalRaw { [weak self] dict in self?.handleExternal(dict) }
    }

    deinit { channel.stopWatching() }

    public var current: SovereignPrefs { lock.withLock { state } }
    public var hasLoadedFile: Bool { lock.withLock { loadedFromDisk } }

    public func setOnExternalChange(_ handler: (@MainActor (SovereignPrefs) -> Void)?) {
        lock.withLock { externalChangeHandler = handler }
    }

    @discardableResult
    public func reloadNow() -> SovereignPrefs {
        guard let dict = channel.readNow() else { return current }
        let next = SovereignPrefs.fromDict(dict)
        return lock.withLock { state = next; loadedFromDisk = true; return next }
    }

    @discardableResult
    public func write(
        language: String? = nil,
        theme: ThemePreference? = nil,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) -> Bool {
        var writtenPrefs: SovereignPrefs?
        let ok = channel.atomicWrite { diskDict in
            var dict = diskDict ?? [:]
            let diskPrefs = diskDict.map(SovereignPrefs.fromDict)
            let base = lock.withLock { state }
            let next = SovereignPrefs(
                schema: (diskDict?["schema"] as? String) ?? SovereignPrefs.schemaVersion,
                language: language ?? diskPrefs?.language ?? base.language,
                theme: theme?.rawValue ?? diskPrefs?.theme ?? base.theme,
                updatedAtMs: nowMs
            )
            dict["schema"] = next.schema; dict["app"] = (diskDict?["app"] as? String) ?? Self.appId
            dict["language"] = next.language; dict["theme"] = next.theme; dict["updated_at_ms"] = next.updatedAtMs
            var values = (dict["values"] as? [String: Any]) ?? [:]
            values["general.language"] = SovereignPrefs.icebergLanguageCode(next.language)
            values["general.theme"] = next.theme
            dict["values"] = values
            writtenPrefs = next
            return dict
        }
        if ok, let next = writtenPrefs { lock.withLock { state = next; loadedFromDisk = true } }
        return ok
    }

    /// Explicit user-triggered sync of current `language` & `theme` into other ALREADY-EXISTING
    /// `apps/<sibling>/config.json` directories. Preserves every sibling's unknown fields and never writes `prefs.json`.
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
            let siblingCfg = siblingDir.appendingPathComponent("config.json", isDirectory: false)
            let ch = SovereignJsonFileChannel(fileURL: siblingCfg, queueLabel: "dev.flx.sovereign.sync.\(name)", tmpPrefix: "config.json")
            let ok = ch.atomicWrite { diskDict in
                var dict = diskDict ?? [:]
                if dict["schema"] == nil { dict["schema"] = SovereignPrefs.schemaVersion }
                if dict["app"] == nil { dict["app"] = name }
                dict["language"] = snap.language; dict["theme"] = snap.theme; dict["updated_at_ms"] = nowMs
                var values = (dict["values"] as? [String: Any]) ?? [:]
                values["general.language"] = SovereignPrefs.icebergLanguageCode(snap.language)
                values["general.theme"] = snap.theme
                dict["values"] = values
                return dict
            }
            if ok { synced.append(name) }
        }
        return synced
    }

    public func startWatching() { channel.startWatching() }
    public func stopWatching() { channel.stopWatching() }
    internal func dispatchOnWatchQueueForTest(_ body: @escaping () -> Void) { channel.dispatchOnWatchQueueForTest(body) }

    private func handleExternal(_ dict: [String: Any]) {
        let next = SovereignPrefs.fromDict(dict)
        let notify: (@MainActor (SovereignPrefs) -> Void)? = lock.withLock {
            let prev = state; state = next; loadedFromDisk = true
            return (prev.language != next.language || prev.theme != next.theme) ? externalChangeHandler : nil
        }
        if let notify { DispatchQueue.main.async { MainActor.assumeIsolated { notify(next) } } }
    }
}
