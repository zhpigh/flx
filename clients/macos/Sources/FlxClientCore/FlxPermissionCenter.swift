// SPDX-License-Identifier: Apache-2.0

import AppKit
import AVFoundation
import Foundation

/// Genuine macOS capabilities used by flx (strictly scoped — zero irrelevant system permissions).
public enum FlxPermissionKind: Int, CaseIterable, Sendable {
    case networkTakeover = 0, localNetworkMesh = 1, launchAtLogin = 2, notifications = 3, camera = 4

    private static let keys = ["network_takeover", "local_network", "launch_at_login", "notifications", "camera"]
    private static let symbols = ["network", "laptopcomputer.and.iphone", "power.circle", "bell", "qrcode.viewfinder"]
    private static let primaryIdx = [0, 2, 6, 7, 3]
    private static let fallbackIdx = [1, 4, 4, 8, 4]

    /// Real macOS system permissions displayed in Settings -> System Permissions
    /// (Launch at Login is owned by Settings -> General).
    public static let systemPermissionKinds: [FlxPermissionKind] = [
        .networkTakeover, .localNetworkMesh, .notifications, .camera
    ]

    public var key: String { Self.keys[rawValue] }
    public init?(key: String) { guard let idx = Self.keys.firstIndex(of: key) else { return nil }; self.init(rawValue: idx) }
    fileprivate var bitMask: UInt8 { 1 << UInt8(rawValue) }
    public var titleKey: String { "perm.\(key).title" }
    public var descriptionKey: String { "perm.\(key).desc" }
    public var privacyKey: String { "perm.\(key).privacy" }
    public var symbolName: String { Self.symbols[rawValue] }
    public var primarySettingsDeepLink: String { FlxPermissionDeepLink.prefix + FlxPermissionDeepLink.targets[Self.primaryIdx[rawValue]] }
    public var fallbackSettingsDeepLink: String { FlxPermissionDeepLink.prefix + FlxPermissionDeepLink.targets[Self.fallbackIdx[rawValue]] }
}

/// Three-state read-only capability status displayed in Settings -> Permissions.
public enum FlxPermissionStatus: UInt8, Equatable, Sendable {
    case enabled = 0, notEnabled = 1, optional = 2
    public var labelKey: String {
        self == .enabled ? "perm.status.enabled" : (self == .notEnabled ? "perm.status.not_enabled" : "perm.status.optional")
    }
}

/// Strict allowlist validator for macOS System Settings deep links.
public enum FlxPermissionDeepLink {
    public static let prefix = "x-apple.systempreferences:"
    internal static let targets: [String] = [
        "com.apple.Network-Settings.extension", "com.apple.preference.network",
        "com.apple.preference.security?Privacy_LocalNetwork", "com.apple.preference.security?Privacy_Camera",
        "com.apple.preference.security?Privacy", "com.apple.preference.security?Firewall",
        "com.apple.LoginItems-Settings.extension", "com.apple.Notifications-Settings.extension",
        "com.apple.preference.notifications"
    ]

    public static func isAllowed(_ raw: String) -> Bool { validatedURL(raw) != nil }

    public static func validatedURL(_ raw: String) -> URL? {
        guard raw.hasPrefix(prefix), !raw.contains(".."), !raw.contains("#"),
              raw.rangeOfCharacter(from: .whitespacesAndNewlines) == nil else { return nil }
        let suffix = String(raw.dropFirst(prefix.count))
        guard targets.contains(suffix), let url = URL(string: raw), url.scheme == "x-apple.systempreferences" else { return nil }
        return url
    }
}

/// Read-only preflight probe closure. Implementations MUST NEVER trigger system prompts.
public typealias FlxPermissionProbe = @Sendable (FlxPermissionKind) -> FlxPermissionStatus

/// Thin in-process macOS bridge for `sovereign.permissions.v1`:
/// read-only TCC preflight, single Just-in-Time Pre-Prompt, `didBecomeActive` hot-mount, allowlisted `NSWorkspace` jumps.
@MainActor
public final class FlxPermissionCenter {
    public static let acknowledgedDefaultsKey = "flx.macos.perm_acknowledged.v1"

    private final class State {
        var packedStatuses: UInt16 = 0x02AA
        let defaults: UserDefaults
        let openURL: @Sendable (URL) -> Bool
        var probe: FlxPermissionProbe
        var hasInitialPreflight = false
        var acknowledgedMask: UInt8 = 0
        var dismissedMask: UInt8 = 0
        var pendingConfirmAction: (@MainActor () -> Void)?
        var pendingHotMount: (kind: FlxPermissionKind, action: @MainActor () -> Void)?
        var activationObserver: NSObjectProtocol?
        weak var observedCenter: NotificationCenter?
        init(defaults: UserDefaults, openURL: @escaping @Sendable (URL) -> Bool, probe: @escaping FlxPermissionProbe) {
            self.defaults = defaults; self.openURL = openURL; self.probe = probe
        }
    }

    public var activePrePrompt: FlxPermissionKind?
    public private(set) var hotMountCount: Int = 0
    public private(set) var lastHotMountedKind: FlxPermissionKind?
    public private(set) var isObservingActivation: Bool = false

    private let s: State

    public var onHotMount: (@MainActor (FlxPermissionKind) -> Void)?
    public var onDidBecomeActive: (@MainActor () -> Void)?
    internal var onStateChange: (@MainActor () -> Void)?

    public init(
        probe: @escaping FlxPermissionProbe = { FlxPermissionCenter.defaultReadOnlyProbe($0) },
        defaults: UserDefaults = .standard,
        openURL: @escaping @Sendable (URL) -> Bool = { NSWorkspace.shared.open($0) }
    ) {
        let st = State(defaults: defaults, openURL: openURL, probe: probe)
        for raw in defaults.stringArray(forKey: Self.acknowledgedDefaultsKey) ?? [] {
            if let k = FlxPermissionKind(key: raw) { st.acknowledgedMask |= k.bitMask }
        }
        self.s = st
    }

    deinit { if let obs = s.activationObserver { s.observedCenter?.removeObserver(obs) } }

    public nonisolated static func defaultReadOnlyProbe(_ kind: FlxPermissionKind) -> FlxPermissionStatus {
        probeLive(kind, sysProxyOn: false, localNet: .optional, loginManager: NativeLaunchAtLoginManager())
    }

    internal nonisolated static func probeLive(
        _ kind: FlxPermissionKind, sysProxyOn: Bool, localNet: FlxPermissionStatus, loginManager: LaunchAtLoginManaging
    ) -> FlxPermissionStatus {
        switch kind {
        case .networkTakeover: return sysProxyOn ? .enabled : .notEnabled
        case .localNetworkMesh: return localNet
        case .launchAtLogin:
            let s = loginManager.currentState()
            return s == .enabled ? .enabled : (s == .requiresApproval ? .notEnabled : .optional)
        case .notifications: return .optional
        case .camera:
            switch AVCaptureDevice.authorizationStatus(for: .video) {
            case .authorized: return .enabled
            case .denied, .restricted: return .notEnabled
            default: return .optional
            }
        }
    }

    public func updateProbe(_ nextProbe: @escaping FlxPermissionProbe) { s.probe = nextProbe }
    public func status(for kind: FlxPermissionKind) -> FlxPermissionStatus {
        FlxPermissionStatus(rawValue: UInt8((s.packedStatuses >> (kind.rawValue * 2)) & 0x3)) ?? .optional
    }

    /// System permissions sorted with unenabled items pinned to the top (`.notEnabled` -> `.optional` -> `.enabled`).
    public func orderedSystemPermissionKinds() -> [FlxPermissionKind] {
        FlxPermissionKind.systemPermissionKinds.enumerated().sorted { lhs, rhs in
            let lRank = permissionSortRank(status(for: lhs.element))
            let rRank = permissionSortRank(status(for: rhs.element))
            return lRank != rRank ? lRank < rRank : lhs.offset < rhs.offset
        }.map(\.element)
    }

    private func permissionSortRank(_ status: FlxPermissionStatus) -> Int {
        switch status {
        case .notEnabled: return 0
        case .optional: return 1
        case .enabled: return 2
        }
    }
    public func isAcknowledged(_ kind: FlxPermissionKind) -> Bool { (s.acknowledgedMask & kind.bitMask) != 0 }
    public func acknowledge(_ kind: FlxPermissionKind) {
        s.dismissedMask &= ~kind.bitMask; s.acknowledgedMask |= kind.bitMask
        s.defaults.set(FlxPermissionKind.allCases.filter(isAcknowledged).map(\.key), forKey: Self.acknowledgedDefaultsKey)
        onStateChange?()
    }
    public func wasDismissedThisSession(_ kind: FlxPermissionKind) -> Bool { (s.dismissedMask & kind.bitMask) != 0 }

    /// Pure read-only status refresh. Detects newly enabled capabilities and hot-mounts them automatically.
    public func preflight() {
        var newlyMask: UInt8 = 0
        for kind in FlxPermissionKind.allCases {
            let prev = status(for: kind)
            let current = s.probe(kind)
            let shift = kind.rawValue * 2
            s.packedStatuses = (s.packedStatuses & ~(UInt16(0x3) << shift)) | (UInt16(current.rawValue) << shift)
            if s.hasInitialPreflight && prev != .enabled && current == .enabled { newlyMask |= kind.bitMask }
        }
        s.hasInitialPreflight = true
        for kind in FlxPermissionKind.allCases where (newlyMask & kind.bitMask) != 0 {
            hotMountCount += 1; lastHotMountedKind = kind
            onHotMount?(kind)
            if s.pendingHotMount?.kind == kind {
                let action = s.pendingHotMount?.action
                s.pendingHotMount = nil
                action?()
            }
        }
        onStateChange?()
    }

    public func startObservingActivation(center: NotificationCenter = .default) {
        stopObservingActivation()
        s.observedCenter = center; isObservingActivation = true
        s.activationObserver = center.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.onDidBecomeActive?(); self?.preflight() }
        }
    }

    public func stopObservingActivation() {
        if let obs = s.activationObserver { s.observedCenter?.removeObserver(obs) }
        s.activationObserver = nil; s.observedCenter = nil; isObservingActivation = false
    }

    @discardableResult
    public func requestAccessIfNeeded(for kind: FlxPermissionKind, requireEnabledStatus: Bool = false, onProceed: @escaping @MainActor () -> Void) -> Bool {
        let current = status(for: kind)
        if requireEnabledStatus ? (current == .enabled) : (current == .enabled || isAcknowledged(kind)) { onProceed(); return true }
        activePrePrompt = kind; s.pendingConfirmAction = onProceed; onStateChange?()
        return false
    }

    public func confirmPrePrompt() {
        guard let kind = activePrePrompt else { return }
        let action = s.pendingConfirmAction
        activePrePrompt = nil; s.pendingConfirmAction = nil
        s.dismissedMask &= ~kind.bitMask; s.acknowledgedMask |= kind.bitMask
        s.defaults.set(FlxPermissionKind.allCases.filter(isAcknowledged).map(\.key), forKey: Self.acknowledgedDefaultsKey)
        onStateChange?(); action?()
    }

    public func dismissPrePrompt() {
        guard let kind = activePrePrompt else { return }
        activePrePrompt = nil; s.pendingConfirmAction = nil
        s.dismissedMask |= kind.bitMask; onStateChange?()
    }

    public func registerPendingHotMount(for kind: FlxPermissionKind, action: @escaping @MainActor () -> Void) {
        s.pendingHotMount = (kind, action)
    }

    @discardableResult
    public func openSystemSettings(for kind: FlxPermissionKind) -> Bool {
        openValidatedDeepLink(kind.primarySettingsDeepLink) || openValidatedDeepLink(kind.fallbackSettingsDeepLink)
    }

    @discardableResult
    public func openValidatedDeepLink(_ raw: String) -> Bool {
        guard let url = FlxPermissionDeepLink.validatedURL(raw) else { return false }
        return s.openURL(url)
    }
}

/// Thin `AppViewModel` bridge for `sovereign.permissions.v1` (strictly read-only on startup).
@MainActor
public extension AppViewModel {
    private func syncLivePermissionProbe() {
        syncLaunchAtLoginStatus()
        permissionCenter.updateProbe(makeLivePermissionProbe())
    }

    func startPermissionCenter(notificationCenter: NotificationCenter = .default) {
        permissionCenter.updateProbe(makeLivePermissionProbe())
        permissionCenter.onDidBecomeActive = { [weak self] in self?.syncLivePermissionProbe() }
        permissionCenter.onHotMount = { [weak self] kind in if kind == .launchAtLogin { self?.syncLaunchAtLoginStatus() } }
        permissionCenter.preflight()
        permissionCenter.startObservingActivation(center: notificationCenter)
    }

    func stopPermissionCenter() { permissionCenter.stopObservingActivation() }
    func refreshPermissions() { syncLivePermissionProbe(); permissionCenter.preflight() }

    func requestMasterSwitchFromUI(_ enable: Bool) {
        let apply: @MainActor () -> Void = { [weak self] in
            Task { await self?.setMasterSwitch(enable); self?.refreshPermissions() }
        }
        guard enable else { apply(); return }
        refreshPermissions()
        permissionCenter.requestAccessIfNeeded(for: .networkTakeover, onProceed: apply)
    }

    func requestLaunchAtLoginFromUI(_ enable: Bool) {
        guard enable else { setLaunchAtLogin(false); refreshPermissions(); return }
        refreshPermissions()
        permissionCenter.requestAccessIfNeeded(for: .launchAtLogin) { [weak self] in
            guard let self else { return }
            self.setLaunchAtLogin(true); self.refreshPermissions()
            if self.launchAtLoginManager.currentState() == .requiresApproval {
                _ = self.permissionCenter.openSystemSettings(for: .launchAtLogin)
            }
        }
    }

    func requestLocalNetworkActionFromUI(_ action: @escaping @MainActor () -> Void) {
        refreshPermissions()
        let blocked = firewallDiagnosis?.status == .blocked
        permissionCenter.requestAccessIfNeeded(for: .localNetworkMesh, requireEnabledStatus: blocked) { [weak self] in
            guard let self else { return }
            if blocked {
                self.permissionCenter.registerPendingHotMount(for: .localNetworkMesh, action: action)
                _ = self.permissionCenter.openSystemSettings(for: .localNetworkMesh)
            } else { action() }
        }
    }

    internal func makeLivePermissionProbe() -> FlxPermissionProbe {
        let sysProxyOn = isSysProxyEnabled, fwStatus = firewallDiagnosis?.status
        let hasPeers = !trustedPeers.isEmpty || !meshPeers.isEmpty
        let loginManager = launchAtLoginManager
        let localNet: FlxPermissionStatus = fwStatus == .blocked ? .notEnabled : ((fwStatus == .open || hasPeers) ? .enabled : .optional)
        return { FlxPermissionCenter.probeLive($0, sysProxyOn: sysProxyOn, localNet: localNet, loginManager: loginManager) }
    }
}
