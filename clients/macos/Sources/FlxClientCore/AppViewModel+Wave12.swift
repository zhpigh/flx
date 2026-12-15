// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 12B hot network recovery & automatic sleep-wake / Wi-Fi switch observer on `AppViewModel`:
/// - `recoverNetwork(reason:)` -> Wave 12A `network.recover` RPC
/// - `startNetworkWakeObserver(...)` / `stopNetworkWakeObserver()` -> debounced wake & path monitor
@MainActor
public extension AppViewModel {
    /// Flush stale connection pools, clear DNS cache, and reset tripped circuits via `network.recover`.
    @discardableResult
    func recoverNetwork(reason: NetworkRecoverReason = .manual) async -> Bool {
        guard !isRecoveringNetwork else { return false }
        isRecoveringNetwork = true
        defer { isRecoveringNetwork = false }

        let env = await transport.recoverNetwork(
            reason: reason.rawValue,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env

        if env.ok, let decoded = env.facts.decode(NetworkRecoverResult.self) {
            lastNetworkRecoverResult = decoded
            isNetworkRecoverError = false
            let summary = formatNetworkRecoverSummary(decoded)
            networkRecoverStatusMessage = summary
            let reasonKey: String
            switch reason {
            case .wake: reasonKey = "logs.ev_recover_wake"
            case .networkChange: reasonKey = "logs.ev_recover_network"
            case .manual: reasonKey = "logs.ev_recover_manual"
            }
            appendRuntimeLog(
                category: .connection,
                source: .system,
                summary: summary,
                detail: localeStore.ui(reasonKey)
            )
            await refreshIfChanged(force: true)
            if isSysProxyEnabled {
                await fetchTrafficStats()
                if activePage == .home || activePage == .connect || activePage == .logs {
                    await fetchConnections()
                }
            }
            return true
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            isNetworkRecoverError = true
            networkRecoverStatusMessage = errText
            appendRuntimeLog(category: .warning, source: .system, summary: errText)
            return false
        }
    }

    /// Format a `NetworkRecoverResult` into a single calm, jargon-free human sentence.
    func formatNetworkRecoverSummary(_ result: NetworkRecoverResult) -> String {
        if result.totalResetCount > 0 {
            return localeStore.ui(
                "recover.done_with_count",
                params: ["count": "\(result.totalResetCount)"]
            )
        }
        return localeStore.ui("recover.done_simple")
    }

    /// Start automatic debounced sleep-wake and network interface change recovery.
    func startNetworkWakeObserver(
        debounceSeconds: TimeInterval = 1.5,
        enableSystemMonitors: Bool = true
    ) {
        stopNetworkWakeObserver()
        let observer = SystemNetworkWakeObserver(
            debounceSeconds: debounceSeconds,
            enableSystemMonitors: enableSystemMonitors
        ) { [weak self] reason in
            Task { @MainActor [weak self] in
                guard let self else { return }
                _ = await self.recoverNetwork(reason: reason)
            }
        }
        networkWakeObserver = observer
        observer.start()
    }

    /// Stop automatic wake/network monitoring and release system notification observers cleanly.
    func stopNetworkWakeObserver() {
        networkWakeObserver?.stop()
        networkWakeObserver = nil
    }
}
