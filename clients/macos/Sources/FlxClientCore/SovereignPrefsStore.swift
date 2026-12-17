// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

@_silgen_name("flock")
private func _flxFlock(_ fd: Int32, _ op: Int32) -> Int32

/// Shared hardened POSIX JSON file channel (`0700` dir, `0600` atomic `.tmp.<pid>.<seq>` rename,
/// `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, `64 KiB` cap, anti-loop FNV-1a fingerprint, and
/// `DispatchSpecificKey`-guarded `DispatchSource` hot sync). Shared by `SovereignPrefsStore` & `SovereignBrainStore`.
internal final class SovereignJsonFileChannel: @unchecked Sendable {
    static let maxFileBytes: Int = 64 * 1024

    struct Fingerprint: Equatable {
        let length: Int
        let fnv1a: UInt64
        static func compute(_ data: Data) -> Fingerprint {
            var h: UInt64 = 0xcbf29ce484222325
            for b in data { h ^= UInt64(b); h &*= 0x100000001b3 }
            return Fingerprint(length: data.count, fnv1a: h)
        }
    }

    let fileURL: URL
    let tmpPrefix: String
    var directoryURL: URL { fileURL.deletingLastPathComponent() }

    private let lock = NSLock()
    private let watchQueue: DispatchQueue
    private let watchQueueKey = DispatchSpecificKey<UInt8>()
    private var lastObservedFp: Fingerprint?
    private var lastSelfWriteFp: Fingerprint?
    private var writeSeq: UInt64 = 0
    private var onExternalRaw: (([String: Any]) -> Void)?
    private var isWatching: Bool = false
    private var ancestorSource: DispatchSourceFileSystemObject?
    private var dirSource: DispatchSourceFileSystemObject?
    private var fileSource: DispatchSourceFileSystemObject?
    private var watchedFileInode: UInt64 = 0
    private var watchedDirInode: UInt64 = 0
    private var pendingReload: DispatchWorkItem?

    init(fileURL: URL, queueLabel: String, tmpPrefix: String) {
        self.fileURL = fileURL
        self.tmpPrefix = tmpPrefix
        self.watchQueue = DispatchQueue(label: queueLabel, qos: .utility)
        self.watchQueue.setSpecific(key: watchQueueKey, value: 1)
    }

    deinit { stopWatching() }

    func setOnExternalRaw(_ handler: (([String: Any]) -> Void)?) {
        lock.withLock { onExternalRaw = handler }
    }

    func readNow() -> [String: Any]? {
        guard let loaded = Self.readSafe(at: fileURL) else { return nil }
        lock.withLock { lastObservedFp = Fingerprint.compute(loaded.raw) }
        return loaded.dict
    }

    @discardableResult
    func atomicWrite(mutate: ([String: Any]?) -> [String: Any]?) -> Bool {
        guard Self.ensureSecureDirectory(directoryURL) else { return false }
        let lockURL = directoryURL.appendingPathComponent("\(tmpPrefix).lock")
        let lockFd = Darwin.open(lockURL.path, O_RDWR | O_CREAT | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard lockFd >= 0 else { return false }
        defer { _ = _flxFlock(lockFd, LOCK_UN); _ = Darwin.close(lockFd) }
        var lst = stat()
        guard Darwin.fstat(lockFd, &lst) == 0, (lst.st_mode & S_IFMT) == S_IFREG, Darwin.fchmod(lockFd, 0o600) == 0 else { return false }
        while _flxFlock(lockFd, LOCK_EX) != 0 {
            if errno == EINTR { continue }
            return false
        }
        guard !Self.isSymlink(fileURL.path) else { return false }
        let disk = Self.readSafe(at: fileURL)
        guard let outDict = mutate(disk?.dict),
              JSONSerialization.isValidJSONObject(outDict),
              var payload = try? JSONSerialization.data(withJSONObject: outDict, options: [.sortedKeys, .prettyPrinted]) else {
            return false
        }
        payload.append(0x0A)
        guard payload.count <= Self.maxFileBytes else { return false }

        let seq: UInt64 = lock.withLock { writeSeq &+= 1; return writeSeq }
        let tmpURL = directoryURL.appendingPathComponent("\(tmpPrefix).tmp.\(getpid()).\(seq)")
        let fp = Fingerprint.compute(payload)
        let prevSelfFp = lock.withLock { () -> Fingerprint? in let old = lastSelfWriteFp; lastSelfWriteFp = fp; return old }

        guard Self.writeTempFile0600(payload, to: tmpURL), Darwin.rename(tmpURL.path, fileURL.path) == 0 else {
            _ = Darwin.unlink(tmpURL.path)
            lock.withLock { lastSelfWriteFp = prevSelfFp }
            return false
        }
        let active = lock.withLock { () -> Bool in lastObservedFp = fp; return isWatching }
        if active { watchQueue.async { [weak self] in self?.rearmWatchers() } }
        return true
    }

    func startWatching() {
        onWatchQueueSync {
            let start = lock.withLock { () -> Bool in if isWatching { return false }; isWatching = true; return true }
            if start { rearmWatchers() }
        }
    }

    func stopWatching() {
        onWatchQueueSync {
            lock.withLock { isWatching = false }
            pendingReload?.cancel(); pendingReload = nil
            fileSource?.cancel(); fileSource = nil; watchedFileInode = 0
            dirSource?.cancel(); dirSource = nil; watchedDirInode = 0
            ancestorSource?.cancel(); ancestorSource = nil
        }
    }

    func dispatchOnWatchQueueForTest(_ body: @escaping () -> Void) { watchQueue.async(execute: body) }

    private func onWatchQueueSync(_ body: () -> Void) {
        if DispatchQueue.getSpecific(key: watchQueueKey) != nil { body() } else { watchQueue.sync(execute: body) }
    }

    private func rearmWatchers() {
        guard lock.withLock({ isWatching }) else { return }
        if let dirIno = Self.inode(directoryURL.path, type: S_IFDIR) {
            if ancestorSource != nil { ancestorSource?.cancel(); ancestorSource = nil }
            if dirSource == nil || watchedDirInode != dirIno {
                dirSource?.cancel(); dirSource = nil; watchedDirInode = dirIno
                dirSource = makeSource(directoryURL.path, flags: O_EVTONLY | O_NOFOLLOW | O_CLOEXEC, mask: [.write, .rename, .delete, .extend, .attrib])
            }
        } else {
            dirSource?.cancel(); dirSource = nil; watchedDirInode = 0
            fileSource?.cancel(); fileSource = nil; watchedFileInode = 0
            let parentPath = directoryURL.deletingLastPathComponent().path
            if ancestorSource == nil, Self.inode(parentPath, type: S_IFDIR) != nil {
                ancestorSource = makeSource(parentPath, flags: O_EVTONLY | O_NOFOLLOW | O_CLOEXEC, mask: [.write, .rename, .attrib])
            }
            return
        }
        if let fileIno = Self.inode(fileURL.path, type: S_IFREG) {
            if fileSource == nil || watchedFileInode != fileIno {
                fileSource?.cancel(); fileSource = nil; watchedFileInode = fileIno
                fileSource = makeSource(fileURL.path, flags: O_EVTONLY | O_NOFOLLOW | O_CLOEXEC, mask: [.write, .rename, .delete, .extend, .attrib, .revoke])
            }
        } else if fileSource != nil {
            fileSource?.cancel(); fileSource = nil; watchedFileInode = 0
        }
    }

    private func makeSource(_ path: String, flags: Int32, mask: DispatchSource.FileSystemEvent) -> DispatchSourceFileSystemObject? {
        let fd = Darwin.open(path, flags)
        guard fd >= 0 else { return nil }
        let src = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: mask, queue: watchQueue)
        src.setEventHandler { [weak self] in self?.scheduleReload() }
        src.setCancelHandler { _ = Darwin.close(fd) }
        src.resume()
        return src
    }

    private func scheduleReload() {
        pendingReload?.cancel()
        let item = DispatchWorkItem { [weak self] in self?.handleWatchEvent() }
        pendingReload = item
        watchQueue.asyncAfter(deadline: .now() + .milliseconds(15), execute: item)
    }

    private func handleWatchEvent() {
        rearmWatchers()
        guard let loaded = Self.readSafe(at: fileURL) else { return }
        let fp = Fingerprint.compute(loaded.raw)
        let cb: (([String: Any]) -> Void)? = lock.withLock {
            if fp == lastSelfWriteFp { lastObservedFp = fp; return nil }
            if fp == lastObservedFp { return nil }
            lastObservedFp = fp; lastSelfWriteFp = nil
            return onExternalRaw
        }
        cb?(loaded.dict)
    }

    private static func isSymlink(_ path: String) -> Bool { inode(path, type: S_IFLNK) != nil }

    private static func inode(_ path: String, type: mode_t) -> UInt64? {
        var st = stat()
        guard Darwin.lstat(path, &st) == 0, (st.st_mode & S_IFMT) == type else { return nil }
        return UInt64(st.st_ino)
    }

    private static func fchmodDirectory0700(_ path: String) -> Bool {
        let fd = Darwin.open(path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { return false }
        defer { _ = Darwin.close(fd) }
        var st = stat()
        guard Darwin.fstat(fd, &st) == 0, (st.st_mode & S_IFMT) == S_IFDIR else { return false }
        return Darwin.fchmod(fd, 0o700) == 0
    }

    private static func ensureSecureDirectory(_ dirURL: URL) -> Bool {
        if fchmodDirectory0700(dirURL.path) { return true }
        if isSymlink(dirURL.path) { return false }
        let parent = dirURL.deletingLastPathComponent()
        if isSymlink(parent.path) { return false }
        try? FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
        if Darwin.mkdir(dirURL.path, 0o700) != 0 && errno != EEXIST { return false }
        return fchmodDirectory0700(dirURL.path)
    }

    private static func writeTempFile0600(_ data: Data, to url: URL) -> Bool {
        let fd = Darwin.open(url.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard fd >= 0 else { return false }
        var ok = Darwin.fchmod(fd, 0o600) == 0
        if ok {
            ok = data.withUnsafeBytes { rawBuf -> Bool in
                guard let base = rawBuf.baseAddress else { return true }
                var written = 0
                while written < rawBuf.count {
                    let n = Darwin.write(fd, base.advanced(by: written), rawBuf.count - written)
                    if n < 0 { if errno == EINTR { continue }; return false }
                    written += n
                }
                return true
            }
        }
        if ok { ok = (Darwin.fsync(fd) == 0) }
        _ = Darwin.close(fd)
        if !ok { _ = Darwin.unlink(url.path) }
        return ok
    }

    private static func readSafe(at fileURL: URL) -> (dict: [String: Any], raw: Data)? {
        guard inode(fileURL.deletingLastPathComponent().path, type: S_IFDIR) != nil else { return nil }
        let fd = Darwin.open(fileURL.path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK)
        guard fd >= 0 else { return nil }
        defer { _ = Darwin.close(fd) }
        var st = stat()
        guard Darwin.fstat(fd, &st) == 0, (st.st_mode & S_IFMT) == S_IFREG,
              st.st_size >= 0, st.st_size <= Int64(maxFileBytes) else { return nil }

        var data = Data()
        data.reserveCapacity(min(Int(st.st_size), maxFileBytes))
        var buf = [UInt8](repeating: 0, count: 4096)
        while true {
            let n = Darwin.read(fd, &buf, buf.count)
            if n < 0 { if errno == EINTR { continue }; return nil }
            if n == 0 { break }
            if data.count + n > maxFileBytes { return nil }
            data.append(contentsOf: buf[0..<n])
        }
        guard let dict = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return nil }
        return (dict, data)
    }
}

/// Canonical shared preferences model for `sovereign.prefs.v1` (`~/.config/sovereign/prefs.json`).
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

    public static func normalizeTheme(_ raw: String) -> String {
        (ThemePreference.fromLegacyRawValue(raw) ?? .system).rawValue
    }

    fileprivate static func fromDict(_ d: [String: Any]) -> SovereignPrefs {
        SovereignPrefs(
            schema: (d["schema"] as? String) ?? schemaVersion,
            language: (d["language"] as? String) ?? "system",
            theme: (d["theme"] as? String) ?? "system",
            updatedAtMs: (d["updated_at_ms"] as? NSNumber)?.int64Value ?? 0
        )
    }
}

/// Shared, install-order-independent `sovereign.prefs.v1` store (`~/.config/sovereign/prefs.json`).
public final class SovereignPrefsStore: @unchecked Sendable {
    public static let maxFileBytes: Int = SovereignJsonFileChannel.maxFileBytes
    public static var defaultFileURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".config/sovereign/prefs.json", isDirectory: false)
    }

    public var fileURL: URL { channel.fileURL }
    public var directoryURL: URL { channel.directoryURL }

    private let channel: SovereignJsonFileChannel
    private let lock = NSLock()
    private var state: SovereignPrefs
    private var loadedFromDisk: Bool
    private var externalChangeHandler: (@MainActor (SovereignPrefs) -> Void)?

    public init(fileURL: URL = SovereignPrefsStore.defaultFileURL) {
        let ch = SovereignJsonFileChannel(fileURL: fileURL, queueLabel: "dev.flx.sovereign.prefs.watch", tmpPrefix: "prefs.json")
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
                schema: SovereignPrefs.schemaVersion,
                language: language ?? diskPrefs?.language ?? base.language,
                theme: theme?.rawValue ?? diskPrefs?.theme ?? base.theme,
                updatedAtMs: nowMs
            )
            dict["schema"] = next.schema; dict["language"] = next.language
            dict["theme"] = next.theme; dict["updated_at_ms"] = next.updatedAtMs
            writtenPrefs = next
            return dict
        }
        if ok, let next = writtenPrefs { lock.withLock { state = next; loadedFromDisk = true } }
        return ok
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
