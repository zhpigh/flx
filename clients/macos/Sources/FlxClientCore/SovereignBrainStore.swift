// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Shared, install-order-independent `sovereign.brain.v1` store (`~/.config/sovereign/brains.json`).
/// Cold-start read-only (0 Key empty state, 0 popups, 0 Keychain, 0 network); reuses `SovereignJsonFileChannel`
/// (`0700` dir / `0600` atomic `.tmp.<pid>.<seq>`, `O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC`, `64 KiB` cap,
/// unknown-field preservation, and `DispatchSpecificKey` `DispatchSource` cross-app hot sync).
public final class SovereignBrainStore: @unchecked Sendable {
    public static let maxFileBytes: Int = SovereignJsonFileChannel.maxFileBytes

    public static var defaultFileURL: URL {
        if let custom = ProcessInfo.processInfo.environment["SOVEREIGN_CONFIG_DIR"]?
            .trimmingCharacters(in: .whitespacesAndNewlines), !custom.isEmpty {
            return URL(fileURLWithPath: custom, isDirectory: true).appendingPathComponent("brains.json", isDirectory: false)
        }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".config/sovereign/brains.json", isDirectory: false)
    }

    public var fileURL: URL { channel.fileURL }
    public var directoryURL: URL { channel.directoryURL }

    private let channel: SovereignJsonFileChannel
    private let lock = NSLock()
    private var state: SovereignBrainConfig
    private var loadedFromDisk: Bool
    private var externalChangeHandler: (@MainActor (SovereignBrainConfig) -> Void)?

    public init(fileURL: URL = SovereignBrainStore.defaultFileURL) {
        let ch = SovereignJsonFileChannel(fileURL: fileURL, queueLabel: "dev.flx.sovereign.brain.watch", tmpPrefix: "brains.json")
        self.channel = ch
        if let dict = ch.readNow() {
            self.state = SovereignBrainCodec.parseConfig(dict); self.loadedFromDisk = true
        } else {
            self.state = .emptyColdStart; self.loadedFromDisk = false
        }
        ch.setOnExternalRaw { [weak self] dict in self?.handleExternal(dict) }
    }

    deinit { channel.stopWatching() }

    public var current: SovereignBrainConfig { lock.withLock { state } }
    public var hasLoadedFile: Bool { lock.withLock { loadedFromDisk } }

    public func setOnExternalChange(_ handler: (@MainActor (SovereignBrainConfig) -> Void)?) {
        lock.withLock { externalChangeHandler = handler }
    }

    @discardableResult
    public func reloadNow() -> SovereignBrainConfig {
        guard let dict = channel.readNow() else { return current }
        let next = SovereignBrainCodec.parseConfig(dict)
        return lock.withLock { state = next; loadedFromDisk = true; return next }
    }

    @discardableResult
    public func mutateAndWrite(
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        _ transform: (inout SovereignBrainConfig) -> Void
    ) -> Bool {
        var written: SovereignBrainConfig?
        let ok = channel.atomicWrite { diskDict in
            var root = diskDict ?? [:]
            var next = diskDict.map(SovereignBrainCodec.parseConfig) ?? lock.withLock { state }
            transform(&next)
            next.schema = SovereignBrainConfig.schemaVersion
            next.revision = max(1, next.revision + 1)
            next.updatedAtEpochMs = nowMs
            SovereignBrainCodec.mergeConfig(next, into: &root)
            SovereignBrainCodec.stripPlaintextSecrets(&root)
            written = next
            return root
        }
        if ok, let next = written { lock.withLock { state = next; loadedFromDisk = true } }
        return ok
    }

    public func startWatching() { channel.startWatching() }
    public func stopWatching() { channel.stopWatching() }
    internal func dispatchOnWatchQueueForTest(_ body: @escaping () -> Void) { channel.dispatchOnWatchQueueForTest(body) }

    private func handleExternal(_ dict: [String: Any]) {
        let next = SovereignBrainCodec.parseConfig(dict)
        let notify: (@MainActor (SovereignBrainConfig) -> Void)? = lock.withLock {
            state = next; loadedFromDisk = true
            return externalChangeHandler
        }
        if let notify { DispatchQueue.main.async { MainActor.assumeIsolated { notify(next) } } }
    }
}
