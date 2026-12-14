// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import Network

/// Lightweight observer for macOS sleep/wake (`NSWorkspace.didWakeNotification`) and
/// network interface / path changes (`NWPathMonitor`).
///
/// Coalesces rapid event storms (e.g. wake + Wi-Fi DHCP + IPv6 interface up) with a
/// configurable debounce window (default 1.5s), ignores the initial `NWPathMonitor`
/// baseline snapshot, and supports clean `stop()` teardown with zero retain cycles.
///
/// RSI #09: Does NOT touch `NSWorkspace.shared` during `init()` — AppKit notification
/// registration happens strictly inside `start()` when `enableSystemMonitors == true`,
/// keeping headless unit tests and `.prohibited` benchmarks completely AppKit-free.
public final class SystemNetworkWakeObserver: @unchecked Sendable {
    private let queue = DispatchQueue(label: "dev.flx.macos.network-wake-observer", qos: .utility)
    private let debounceSeconds: TimeInterval
    private let enableSystemMonitors: Bool
    private let onTrigger: @Sendable (NetworkRecoverReason) -> Void

    private var isStarted: Bool = false
    private var pathMonitor: NWPathMonitor?
    private var wakeObserverToken: NSObjectProtocol?
    private var lastPathSignature: String?
    private var pendingWorkItem: DispatchWorkItem?
    private var pendingReason: NetworkRecoverReason?

    public init(
        debounceSeconds: TimeInterval = 1.5,
        enableSystemMonitors: Bool = true,
        onTrigger: @escaping @Sendable (NetworkRecoverReason) -> Void
    ) {
        self.debounceSeconds = max(0.01, debounceSeconds)
        self.enableSystemMonitors = enableSystemMonitors
        self.onTrigger = onTrigger
    }

    deinit {
        stop()
    }

    /// Start observing system sleep/wake and active network path changes.
    public func start() {
        queue.sync {
            guard !isStarted else { return }
            isStarted = true
            guard enableSystemMonitors else { return }

            let monitor = NWPathMonitor()
            monitor.pathUpdateHandler = { [weak self] path in
                self?.handlePathUpdateOnQueue(path)
            }
            monitor.start(queue: queue)
            pathMonitor = monitor

            let center = NSWorkspace.shared.notificationCenter
            wakeObserverToken = center.addObserver(
                forName: NSWorkspace.didWakeNotification,
                object: nil,
                queue: nil
            ) { [weak self] _ in
                self?.notifyEvent(.wake)
            }
        }
    }

    /// Gracefully stop all monitors, cancel any pending debounced trigger, and release tokens.
    public func stop() {
        queue.sync {
            pendingWorkItem?.cancel()
            pendingWorkItem = nil
            pendingReason = nil
            lastPathSignature = nil

            if let monitor = pathMonitor {
                monitor.pathUpdateHandler = nil
                monitor.cancel()
                pathMonitor = nil
            }
            if let token = wakeObserverToken {
                NSWorkspace.shared.notificationCenter.removeObserver(token)
                wakeObserverToken = nil
            }
            isStarted = false
        }
    }

    /// Inject a wake or network-change event through the debounce coalescer.
    /// Useful both internally and for deterministic unit testing without AppKit/NWPathMonitor.
    public func notifyEvent(_ reason: NetworkRecoverReason) {
        queue.async { [weak self] in
            self?.scheduleDebouncedOnQueue(reason)
        }
    }

    /// Pure signature helper extracting the relevant network interface topology from `NWPath`.
    internal static func pathSignature(for path: NWPath) -> String {
        let ifaceList = path.availableInterfaces
            .map { "\($0.name):\(interfaceKind($0.type))" }
            .sorted()
            .joined(separator: ",")
        return "\(statusKind(path.status))|\(ifaceList)|v4:\(path.supportsIPv4)|v6:\(path.supportsIPv6)"
    }

    private func handlePathUpdateOnQueue(_ path: NWPath) {
        guard isStarted else { return }
        let signature = Self.pathSignature(for: path)
        guard let previous = lastPathSignature else {
            // Baseline snapshot on startup must not fire a spurious recovery.
            lastPathSignature = signature
            return
        }
        guard signature != previous else { return }
        lastPathSignature = signature
        guard path.status == .satisfied else { return }
        scheduleDebouncedOnQueue(.networkChange)
    }

    private func scheduleDebouncedOnQueue(_ reason: NetworkRecoverReason) {
        guard isStarted else { return }
        // Preserve `.wake` over `.networkChange` when a wake storm fires both events together.
        if pendingReason != .wake {
            pendingReason = reason
        }
        pendingWorkItem?.cancel()

        let work = DispatchWorkItem { [weak self] in
            guard let self, self.isStarted else { return }
            let firedReason = self.pendingReason ?? reason
            self.pendingReason = nil
            self.pendingWorkItem = nil
            self.onTrigger(firedReason)
        }
        pendingWorkItem = work
        queue.asyncAfter(deadline: .now() + debounceSeconds, execute: work)
    }

    private static func statusKind(_ status: NWPath.Status) -> String {
        switch status {
        case .satisfied: return "satisfied"
        case .unsatisfied: return "unsatisfied"
        case .requiresConnection: return "requiresConnection"
        @unknown default: return "unknown"
        }
    }

    private static func interfaceKind(_ type: NWInterface.InterfaceType) -> String {
        switch type {
        case .wifi: return "wifi"
        case .wiredEthernet: return "ethernet"
        case .cellular: return "cellular"
        case .loopback: return "loopback"
        case .other: return "other"
        @unknown default: return "unknown"
        }
    }
}
