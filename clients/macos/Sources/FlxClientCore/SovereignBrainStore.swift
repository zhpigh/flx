// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Thin read/write bridge for shared `sovereign.brain.v1` (`~/.config/sovereign/brains.json`, `0600`).
/// Cold-start read-only (0 Key empty state, 0 popups, 0 Keychain, 0 network); delegates POSIX hardening
/// and cross-app `DispatchSource` hot sync to `SovereignSyncedStore`.
public final class SovereignBrainStore: @unchecked Sendable {
    public static let maxFileBytes: Int = SovereignJsonFileChannel.maxFileBytes
    public static var defaultFileURL: URL {
        SovereignJsonFileChannel.defaultSovereignRootURL.appendingPathComponent("brains.json", isDirectory: false)
    }

    private let backing: SovereignSyncedStore<SovereignBrainConfig>

    public var fileURL: URL { backing.channel.fileURL }
    public var directoryURL: URL { backing.channel.directoryURL }
    public var current: SovereignBrainConfig { backing.current }
    public var hasLoadedFile: Bool { backing.hasLoadedFile }

    public init(fileURL: URL = SovereignBrainStore.defaultFileURL) {
        self.backing = SovereignSyncedStore(
            fileURL: fileURL,
            queueLabel: "dev.flx.sovereign.brain.watch",
            tmpPrefix: "brains.json",
            defaultValue: .emptyColdStart,
            decode: SovereignBrainCodec.parseConfig
        )
    }

    public func setOnExternalChange(_ handler: (@MainActor (SovereignBrainConfig) -> Void)?) { backing.setOnExternalChange(handler) }
    @discardableResult public func reloadNow() -> SovereignBrainConfig { backing.reloadNow() }
    public func startWatching() { backing.channel.startWatching() }
    public func stopWatching() { backing.channel.stopWatching() }
    internal func dispatchOnWatchQueueForTest(_ body: @escaping () -> Void) { backing.channel.dispatchOnWatchQueueForTest(body) }

    @discardableResult
    public func mutateAndWrite(
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        _ transform: (inout SovereignBrainConfig) -> Void
    ) -> Bool {
        backing.atomicUpdate { diskDict, base in
            var root = diskDict ?? [:]
            var next = diskDict.map(SovereignBrainCodec.parseConfig) ?? base
            transform(&next)
            next.schema = SovereignBrainConfig.schemaVersion
            next.revision = max(1, next.revision + 1)
            next.updatedAtEpochMs = nowMs
            SovereignBrainCodec.mergeConfig(next, into: &root)
            return (next, root)
        }
    }
}
