// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Live UDP LAN nearby discovery (`mesh.nearby_discover`) & 6-digit SAS (`mesh.sas_code`) orchestration.
@MainActor
public extension AppViewModel {
    var nearbyDevices: [DiscoveredNearbyDevice] {
        get { v1State.nearbyState.nearbyDevices }
        set { v1State.nearbyState.nearbyDevices = newValue; v1State.notifyChange() }
    }

    var isScanningNearby: Bool {
        get { v1State.nearbyState.isScanningNearby }
        set { v1State.nearbyState.isScanningNearby = newValue; v1State.notifyChange() }
    }

    /// Trigger a real UDP LAN nearby device discovery scan (`mesh.nearby_discover`).
    @discardableResult
    func discoverNearbyDevices(scanMs: UInt64 = 280, targets: [String] = []) async -> [DiscoveredNearbyDevice] {
        v1State.nearbyState.isScanningNearby = true
        v1State.nearbyState.lastScanError = nil
        v1State.notifyChange()
        defer {
            v1State.nearbyState.isScanningNearby = false
            v1State.notifyChange()
        }
        let env = await transport.meshNearbyDiscover(
            scanMs: scanMs,
            targets: targets,
            locale: localeStore.requestedLocale
        )
        if env.ok, case .array(let rawItems) = env.facts["devices"] {
            let decoded = rawItems.compactMap(DiscoveredNearbyDevice.init(json:))
            v1State.nearbyState.nearbyDevices = decoded
            v1State.notifyChange()
            return decoded
        }
        if !env.ok {
            v1State.nearbyState.lastScanError = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        }
        return v1State.nearbyState.nearbyDevices
    }

    /// Compute the deterministic 6-digit SAS code (`NNN NNN`) with a remote peer via `mesh.sas_code`.
    func fetchSasCode(peerPubkeyHex: String? = nil, peerId: String? = nil) async -> MeshSasCodeResult? {
        let env = await transport.meshSasCode(
            peerPubkeyHex: peerPubkeyHex,
            peerId: peerId,
            locale: localeStore.requestedLocale
        )
        guard env.ok else { return nil }
        return MeshSasCodeResult(json: env.facts)
    }

    /// Open the unified Pair Device modal.
    /// Per owner refinement: ALL `+` / add / pair triggers default to Tab 1 (`shareTab == false`, "添加设备");
    /// ONLY explicit `↑ 分享链接` buttons pass `shareTab: true`.
    func openPairModal(shareTab: Bool = false, lanId: String? = nil) {
        requestLocalNetworkActionFromUI { [weak self] in
            guard let self else { return }
            if let lanId, !lanId.isEmpty {
                self.v1State.nearbyState.targetLanId = lanId
            }
            self.pairSheetInitialJoinMode = !shareTab
            self.lastPairInspectResult = nil
            self.pairJoinError = nil
            self.isPairSheetPresented = true
            _flxRunTask {
                await self.discoverNearbyDevices()
                await self.fetchPendingPairRequests()
            }
            if shareTab && self.activePairSession == nil && !self.isCreatingPair {
                _flxRunTask { await self.createPairingCode() }
            }
        }
    }
}
