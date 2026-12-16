// SPDX-License-Identifier: Apache-2.0

import AppKit
import Foundation
import Network

/// Lightweight observer for macOS sleep/wake (`NSWorkspace.didWakeNotification`) and
/// network interface / path changes (`NWPathMonitor`).
///
/// Concurrency & deadlock invariants:
/// - Mutable state is guarded strictly by a short-lived `NSLock` (`stateLock`), never `queue.sync`.
/// - `onTrigger` is ALWAYS dispatched asynchronously to `callbackQueue` after releasing `stateLock`,
///   so calling `stop()` or releasing the last reference (`deinit`) inside `onTrigger` or on
///   `monitorQueue` can never deadlock (`EXC_BAD_INSTRUCTION` impossible).
/// - Coalesces rapid wake/DHCP/IPv6 storms with a configurable debounce window (default 1.5s),
///   preserves `.wake` over `.networkChange`, and ignores the initial `NWPathMonitor` baseline.
///
/// RSI #09: Does NOT touch `NSWorkspace.shared` during `init()` — AppKit notification
/// registration happens strictly inside `start()` when `enableSystemMonitors == true`,
/// keeping headless unit tests and `.prohibited` benchmarks completely AppKit-free.
public final class SystemNetworkWakeObserver: @unchecked Sendable {
    private let stateLock = NSLock()
    private let monitorQueue = DispatchQueue(label: "dev.flx.macos.network-wake-monitor", qos: .utility)
    private let callbackQueue = DispatchQueue(label: "dev.flx.macos.network-wake-callback", qos: .utility)
    private let debounceSeconds: TimeInterval
    private let enableSystemMonitors: Bool
    private let onTrigger: @Sendable (NetworkRecoverReason) -> Void

    private var isStarted: Bool = false
    private var pathMonitor: NWPathMonitor?
    private var wakeObserverToken: NSObjectProtocol?
    private var lastPathSignature: String?
    private var pendingWorkItem: DispatchWorkItem?
    private var pendingReason: NetworkRecoverReason?
    private var pendingGeneration: UInt64 = 0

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
    /// P2-5: Registers `NSWorkspace` observer strictly outside `stateLock` to prevent lock-order inversion.
    public func start() {
        var monitorToStart: NWPathMonitor?
        var shouldRegisterWake = false

        stateLock.lock()
        if !isStarted {
            isStarted = true
            if enableSystemMonitors {
                let monitor = NWPathMonitor()
                monitor.pathUpdateHandler = { [weak self] path in
                    self?.handlePathUpdate(path)
                }
                pathMonitor = monitor
                monitorToStart = monitor
                shouldRegisterWake = true
            }
        }
        stateLock.unlock()

        if shouldRegisterWake {
            let center = NSWorkspace.shared.notificationCenter
            let token = center.addObserver(
                forName: NSWorkspace.didWakeNotification,
                object: nil,
                queue: nil
            ) { [weak self] _ in
                self?.notifyEvent(.wake)
            }
            var removeImmediately = false
            stateLock.lock()
            if isStarted && wakeObserverToken == nil {
                wakeObserverToken = token
            } else {
                removeImmediately = true
            }
            stateLock.unlock()
            if removeImmediately {
                center.removeObserver(token)
            }
        }

        monitorToStart?.start(queue: monitorQueue)
    }

    /// Gracefully stop all monitors, cancel any pending debounced trigger, and release tokens.
    /// Safe to invoke reentrantly from `onTrigger`, from `deinit`, or from any thread/queue.
    public func stop() {
        stateLock.lock()
        let workToCancel = pendingWorkItem
        pendingWorkItem = nil
        pendingReason = nil
        pendingGeneration &+= 1
        lastPathSignature = nil

        let monitorToCancel = pathMonitor
        pathMonitor = nil

        let tokenToRemove = wakeObserverToken
        wakeObserverToken = nil

        isStarted = false
        stateLock.unlock()

        workToCancel?.cancel()
        if let monitorToCancel {
            monitorToCancel.pathUpdateHandler = nil
            monitorToCancel.cancel()
        }
        if let tokenToRemove {
            NSWorkspace.shared.notificationCenter.removeObserver(tokenToRemove)
        }
    }

    /// Inject a wake or network-change event through the debounce coalescer.
    /// Useful both internally and for deterministic unit testing without AppKit/NWPathMonitor.
    public func notifyEvent(_ reason: NetworkRecoverReason) {
        scheduleDebounced(reason)
    }

    /// Pure signature helper extracting the relevant network interface topology from `NWPath`.
    internal static func pathSignature(for path: NWPath) -> String {
        let ifaceList = path.availableInterfaces
            .map { "\($0.name):\(interfaceKind($0.type))" }
            .sorted()
            .joined(separator: ",")
        return "\(statusKind(path.status))|\(ifaceList)|v4:\(path.supportsIPv4)|v6:\(path.supportsIPv6)"
    }

    private func handlePathUpdate(_ path: NWPath) {
        let signature = Self.pathSignature(for: path)
        var shouldTrigger = false

        stateLock.lock()
        if isStarted {
            if let previous = lastPathSignature {
                if signature != previous {
                    lastPathSignature = signature
                    shouldTrigger = (path.status == .satisfied)
                }
            } else {
                // Baseline snapshot on startup must not fire a spurious recovery.
                lastPathSignature = signature
            }
        }
        stateLock.unlock()

        if shouldTrigger {
            scheduleDebounced(.networkChange)
        }
    }

    private func scheduleDebounced(_ reason: NetworkRecoverReason) {
        var oldWork: DispatchWorkItem?
        var newWork: DispatchWorkItem?

        stateLock.lock()
        if isStarted {
            // Preserve `.wake` over `.networkChange` when a wake storm fires both events together.
            if pendingReason != .wake {
                pendingReason = reason
            }
            oldWork = pendingWorkItem
            pendingGeneration &+= 1
            let generation = pendingGeneration

            let work = DispatchWorkItem { [weak self] in
                guard let self else { return }
                let firedReason: NetworkRecoverReason?
                let callback: (@Sendable (NetworkRecoverReason) -> Void)?

                self.stateLock.lock()
                if self.isStarted && self.pendingGeneration == generation {
                    firedReason = self.pendingReason ?? reason
                    self.pendingReason = nil
                    self.pendingWorkItem = nil
                    callback = self.onTrigger
                } else {
                    firedReason = nil
                    callback = nil
                }
                self.stateLock.unlock()

                if let firedReason, let callback {
                    self.callbackQueue.async {
                        callback(firedReason)
                    }
                }
            }
            pendingWorkItem = work
            newWork = work
        }
        stateLock.unlock()

        oldWork?.cancel()
        if let newWork {
            monitorQueue.asyncAfter(deadline: .now() + debounceSeconds, execute: newWork)
        }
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
