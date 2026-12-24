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

    static var defaultSovereignRootURL: URL {
        let custom = _flxTrim(ProcessInfo.processInfo.environment["SOVEREIGN_CONFIG_DIR"])
        if !custom.isEmpty { return URL(fileURLWithPath: custom, isDirectory: true) }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/sovereign", isDirectory: true)
    }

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

    private struct WatchState {
        var lastObservedFp: Fingerprint?
        var lastSelfWriteFp: Fingerprint?
        var writeSeq: UInt64 = 0
        var onExternalRaw: (([String: Any]) -> Void)?
        var isWatching: Bool = false
        var ancestorSource: DispatchSourceFileSystemObject?
        var dirSource: DispatchSourceFileSystemObject?
        var fileSource: DispatchSourceFileSystemObject?
        var watchedFileInode: UInt64 = 0
        var watchedDirInode: UInt64 = 0
        var pendingReload: DispatchWorkItem?
    }

    private let lock = NSLock()
    private let watchQueue: DispatchQueue
    private let watchQueueKey = DispatchSpecificKey<UInt8>()
    private var s = WatchState()

    init(fileURL: URL, queueLabel: String, tmpPrefix: String) {
        self.fileURL = fileURL
        self.tmpPrefix = tmpPrefix
        self.watchQueue = DispatchQueue(label: queueLabel, qos: .utility)
        self.watchQueue.setSpecific(key: watchQueueKey, value: 1)
    }

    deinit { stopWatching() }

    func setOnExternalRaw(_ handler: (([String: Any]) -> Void)?) {
        lock.withLock { s.onExternalRaw = handler }
    }

    func readNow() -> [String: Any]? {
        guard let loaded = Self.readSafe(at: fileURL) else { return nil }
        lock.withLock { s.lastObservedFp = Fingerprint.compute(loaded.raw) }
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

        let seq: UInt64 = lock.withLock { s.writeSeq &+= 1; return s.writeSeq }
        let tmpURL = directoryURL.appendingPathComponent("\(tmpPrefix).tmp.\(getpid()).\(seq)")
        let fp = Fingerprint.compute(payload)
        let prevSelfFp = lock.withLock { () -> Fingerprint? in let old = s.lastSelfWriteFp; s.lastSelfWriteFp = fp; return old }

        guard Self.writeTempFile0600(payload, to: tmpURL), Darwin.rename(tmpURL.path, fileURL.path) == 0 else {
            _ = Darwin.unlink(tmpURL.path)
            lock.withLock { s.lastSelfWriteFp = prevSelfFp }
            return false
        }
        let active = lock.withLock { () -> Bool in s.lastObservedFp = fp; return s.isWatching }
        if active { watchQueue.async { [weak self] in self?.rearmWatchers() } }
        return true
    }

    func startWatching() {
        onWatchQueueSync {
            let start = lock.withLock { () -> Bool in if s.isWatching { return false }; s.isWatching = true; return true }
            if start { rearmWatchers() }
        }
    }

    func stopWatching() {
        onWatchQueueSync {
            lock.withLock { s.isWatching = false }
            s.pendingReload?.cancel(); s.pendingReload = nil
            s.fileSource?.cancel(); s.fileSource = nil; s.watchedFileInode = 0
            s.dirSource?.cancel(); s.dirSource = nil; s.watchedDirInode = 0
            s.ancestorSource?.cancel(); s.ancestorSource = nil
        }
    }

    func dispatchOnWatchQueueForTest(_ body: @escaping () -> Void) { watchQueue.async(execute: body) }

    private func onWatchQueueSync(_ body: () -> Void) {
        if DispatchQueue.getSpecific(key: watchQueueKey) != nil { body() } else { watchQueue.sync(execute: body) }
    }

    private func rearmWatchers() {
        guard lock.withLock({ s.isWatching }) else { return }
        if let dirIno = Self.inode(directoryURL.path, type: S_IFDIR) {
            if s.ancestorSource != nil { s.ancestorSource?.cancel(); s.ancestorSource = nil }
            if s.dirSource == nil || s.watchedDirInode != dirIno {
                s.dirSource?.cancel(); s.dirSource = nil; s.watchedDirInode = dirIno
                s.dirSource = makeSource(directoryURL.path, flags: O_EVTONLY | O_NOFOLLOW | O_CLOEXEC, mask: [.write, .rename, .delete, .extend, .attrib])
            }
        } else {
            s.dirSource?.cancel(); s.dirSource = nil; s.watchedDirInode = 0
            s.fileSource?.cancel(); s.fileSource = nil; s.watchedFileInode = 0
            let parentPath = directoryURL.deletingLastPathComponent().path
            if s.ancestorSource == nil, Self.inode(parentPath, type: S_IFDIR) != nil {
                s.ancestorSource = makeSource(parentPath, flags: O_EVTONLY | O_NOFOLLOW | O_CLOEXEC, mask: [.write, .rename, .attrib])
            }
            return
        }
        if let fileIno = Self.inode(fileURL.path, type: S_IFREG) {
            if s.fileSource == nil || s.watchedFileInode != fileIno {
                s.fileSource?.cancel(); s.fileSource = nil; s.watchedFileInode = fileIno
                s.fileSource = makeSource(fileURL.path, flags: O_EVTONLY | O_NOFOLLOW | O_CLOEXEC, mask: [.write, .rename, .delete, .extend, .attrib, .revoke])
            }
        } else if s.fileSource != nil {
            s.fileSource?.cancel(); s.fileSource = nil; s.watchedFileInode = 0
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
        s.pendingReload?.cancel()
        let item = DispatchWorkItem { [weak self] in self?.handleWatchEvent() }
        s.pendingReload = item
        watchQueue.asyncAfter(deadline: .now() + .milliseconds(15), execute: item)
    }

    private func handleWatchEvent() {
        rearmWatchers()
        guard let loaded = Self.readSafe(at: fileURL) else { return }
        let fp = Fingerprint.compute(loaded.raw)
        let cb: (([String: Any]) -> Void)? = lock.withLock {
            if fp == s.lastSelfWriteFp { s.lastObservedFp = fp; return nil }
            if fp == s.lastObservedFp { return nil }
            s.lastObservedFp = fp; s.lastSelfWriteFp = nil
            return s.onExternalRaw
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
        let grandParent = parent.deletingLastPathComponent()
        if isSymlink(grandParent.path) { return false }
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

/// Shared synchronized file-backed state holder for thin sovereign config bridges (`SovereignPrefsStore` & `SovereignBrainStore`).
internal final class SovereignSyncedStore<Value: Sendable>: @unchecked Sendable {
    let channel: SovereignJsonFileChannel
    private let lock = NSLock()
    private let decode: ([String: Any]) -> Value
    private let shouldNotify: (Value, Value) -> Bool
    private var state: Value
    private var loadedFromDisk: Bool
    private var externalChangeHandler: (@MainActor (Value) -> Void)?

    init(
        fileURL: URL,
        queueLabel: String,
        tmpPrefix: String,
        defaultValue: Value,
        decode: @escaping ([String: Any]) -> Value,
        shouldNotify: @escaping (Value, Value) -> Bool = { _, _ in true }
    ) {
        let ch = SovereignJsonFileChannel(fileURL: fileURL, queueLabel: queueLabel, tmpPrefix: tmpPrefix)
        self.channel = ch
        self.decode = decode
        self.shouldNotify = shouldNotify
        if let dict = ch.readNow() {
            self.state = decode(dict); self.loadedFromDisk = true
        } else {
            self.state = defaultValue; self.loadedFromDisk = false
        }
        ch.setOnExternalRaw { [weak self] dict in self?.handleExternal(dict) }
    }

    deinit { channel.stopWatching() }

    var current: Value { lock.withLock { state } }
    var hasLoadedFile: Bool { lock.withLock { loadedFromDisk } }

    func setOnExternalChange(_ handler: (@MainActor (Value) -> Void)?) {
        lock.withLock { externalChangeHandler = handler }
    }

    @discardableResult
    func reloadNow() -> Value {
        guard let dict = channel.readNow() else { return current }
        let next = decode(dict)
        return lock.withLock { state = next; loadedFromDisk = true; return next }
    }

    @discardableResult
    func atomicUpdate(_ transform: ([String: Any]?, Value) -> (Value, [String: Any])?) -> Bool {
        var written: Value?
        let ok = channel.atomicWrite { diskDict in
            let base = lock.withLock { state }
            guard let (next, outDict) = transform(diskDict, base) else { return nil }
            written = next
            return outDict
        }
        if ok, let next = written { lock.withLock { state = next; loadedFromDisk = true } }
        return ok
    }

    private func handleExternal(_ dict: [String: Any]) {
        let next = decode(dict)
        let notify: (@MainActor (Value) -> Void)? = lock.withLock {
            let prev = state; state = next; loadedFromDisk = true
            return shouldNotify(prev, next) ? externalChangeHandler : nil
        }
        if let notify { DispatchQueue.main.async { MainActor.assumeIsolated { notify(next) } } }
    }
}
