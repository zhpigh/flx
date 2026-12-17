// SPDX-License-Identifier: Apache-2.0

import AppKit
import AVFoundation
import Foundation

/// Genuine macOS capabilities used by flx (strictly scoped — zero irrelevant system permissions).
public enum FlxPermissionKind: Int, CaseIterable, Sendable {
    case networkTakeover = 0
    case localNetworkMesh = 1
    case launchAtLogin = 2
    case notifications = 3
    case camera = 4

    private static let keys = ["network_takeover", "local_network", "launch_at_login", "notifications", "camera"]
    private static let symbols = ["network", "laptopcomputer.and.iphone", "power.circle", "bell", "qrcode.viewfinder"]
    private static let primaryIdx = [0, 2, 6, 7, 3]
    private static let fallbackIdx = [1, 4, 4, 8, 4]

    public var key: String { Self.keys[rawValue] }

    public init?(key: String) {
        guard let idx = Self.keys.firstIndex(of: key) else { return nil }
        self.init(rawValue: idx)
    }

    fileprivate var bitMask: UInt8 { 1 << UInt8(rawValue) }
    public var titleKey: String { "perm." + key + ".title" }
    public var descriptionKey: String { "perm." + key + ".desc" }
    public var privacyKey: String { "perm." + key + ".privacy" }
    public var symbolName: String { Self.symbols[rawValue] }
    public var primarySettingsDeepLink: String { FlxPermissionDeepLink.prefix + FlxPermissionDeepLink.targets[Self.primaryIdx[rawValue]] }
    public var fallbackSettingsDeepLink: String { FlxPermissionDeepLink.prefix + FlxPermissionDeepLink.targets[Self.fallbackIdx[rawValue]] }
}

/// Three-state read-only capability status displayed in Settings -> Permissions.
public enum FlxPermissionStatus: UInt8, Equatable, Sendable {
    case enabled = 0
    case notEnabled = 1
    case optional = 2

    public var labelKey: String {
        switch self {
        case .enabled: return "perm.status.enabled"
        case .notEnabled: return "perm.status.not_enabled"
        case .optional: return "perm.status.optional"
        }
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
        guard targets.contains(suffix), let url = URL(string: raw),
              url.scheme == "x-apple.systempreferences" else { return nil }
        return url
    }
}

/// Read-only preflight probe closure. Implementations MUST NEVER trigger system prompts.
public typealias FlxPermissionProbe = @Sendable (FlxPermissionKind) -> FlxPermissionStatus

/// Unified `sovereign.permissions.v1` permission center for flx on macOS:
/// - Zero cold-launch system prompts (strictly read-only `preflight()`)
/// - At most one gentle Just-in-Time Pre-Prompt at a time (no carpet-bombing)
/// - Automatic `NSApplication.didBecomeActiveNotification` refresh & hot-mount on return
/// - Strict deep-link allowlist validation with safe fallback
@MainActor
public final class FlxPermissionCenter {
    public static let acknowledgedDefaultsKey = "flx.macos.perm_acknowledged.v1"

    // Packed 2-bit status per FlxPermissionKind (initial: all .optional == 2 -> 0b10_10_10_10_10 = 0x2AA).
    private var packedStatuses: UInt16 = 0x02AA
    public var activePrePrompt: FlxPermissionKind?
    public private(set) var hotMountCount: Int = 0
    public private(set) var lastHotMountedKind: FlxPermissionKind?
    public private(set) var isObservingActivation: Bool = false

    private let defaults: UserDefaults
    private let openURL: @Sendable (URL) -> Bool
    private var probe: FlxPermissionProbe
    private var hasInitialPreflight: Bool = false
    private var acknowledgedMask: UInt8 = 0
    private var dismissedMask: UInt8 = 0
    private var pendingConfirmAction: (@MainActor () -> Void)?
    private var pendingHotMountKind: FlxPermissionKind?
    private var pendingHotMountAction: (@MainActor () -> Void)?
    private var activationObserver: NSObjectProtocol?
    private weak var observedCenter: NotificationCenter?

    public var onHotMount: (@MainActor (FlxPermissionKind) -> Void)?
    public var onDidBecomeActive: (@MainActor () -> Void)?
    internal var onStateChange: (@MainActor () -> Void)?

    public init(
        probe: @escaping FlxPermissionProbe = FlxPermissionCenter.defaultReadOnlyProbe,
        defaults: UserDefaults = .standard,
        openURL: @escaping @Sendable (URL) -> Bool = { NSWorkspace.shared.open($0) }
    ) {
        self.probe = probe
        self.defaults = defaults
        self.openURL = openURL
        if let saved = defaults.stringArray(forKey: Self.acknowledgedDefaultsKey) {
            for raw in saved { if let k = FlxPermissionKind(key: raw) { acknowledgedMask |= k.bitMask } }
        }
    }

    deinit { if let obs = activationObserver, let center = observedCenter { center.removeObserver(obs) } }

    public nonisolated static func defaultReadOnlyProbe(_ kind: FlxPermissionKind) -> FlxPermissionStatus {
        probeLive(kind, sysProxyOn: false, localNet: .optional, loginManager: NativeLaunchAtLoginManager())
    }

    internal nonisolated static func probeLive(
        _ kind: FlxPermissionKind,
        sysProxyOn: Bool,
        localNet: FlxPermissionStatus,
        loginManager: LaunchAtLoginManaging
    ) -> FlxPermissionStatus {
        switch kind {
        case .networkTakeover: return sysProxyOn ? .enabled : .notEnabled
        case .localNetworkMesh: return localNet
        case .launchAtLogin:
            switch loginManager.currentState() {
            case .enabled: return .enabled
            case .requiresApproval: return .notEnabled
            case .disabled: return .optional
            }
        case .notifications: return .optional
        case .camera:
            switch AVCaptureDevice.authorizationStatus(for: .video) {
            case .authorized: return .enabled
            case .denied, .restricted: return .notEnabled
            case .notDetermined: return .optional
            @unknown default: return .optional
            }
        }
    }

    public func updateProbe(_ nextProbe: @escaping FlxPermissionProbe) { self.probe = nextProbe }

    public func status(for kind: FlxPermissionKind) -> FlxPermissionStatus {
        let bits = UInt8((packedStatuses >> (kind.rawValue * 2)) & 0x3)
        return FlxPermissionStatus(rawValue: bits) ?? .optional
    }

    private func setStatus(_ value: FlxPermissionStatus, for kind: FlxPermissionKind) {
        let shift = kind.rawValue * 2
        packedStatuses = (packedStatuses & ~(UInt16(0x3) << shift)) | (UInt16(value.rawValue) << shift)
    }

    public func isAcknowledged(_ kind: FlxPermissionKind) -> Bool { (acknowledgedMask & kind.bitMask) != 0 }
    public func wasDismissedThisSession(_ kind: FlxPermissionKind) -> Bool { (dismissedMask & kind.bitMask) != 0 }

    /// Pure read-only status refresh. Detects newly enabled capabilities and hot-mounts them automatically.
    public func preflight() {
        var newlyMask: UInt8 = 0
        for kind in FlxPermissionKind.allCases {
            let prev = status(for: kind)
            let current = probe(kind)
            setStatus(current, for: kind)
            if hasInitialPreflight && prev != .enabled && current == .enabled {
                newlyMask |= kind.bitMask
            }
        }
        hasInitialPreflight = true

        if newlyMask != 0 {
            for kind in FlxPermissionKind.allCases where (newlyMask & kind.bitMask) != 0 {
                hotMountCount += 1
                lastHotMountedKind = kind
                onHotMount?(kind)
                if pendingHotMountKind == kind {
                    let action = pendingHotMountAction
                    pendingHotMountKind = nil
                    pendingHotMountAction = nil
                    action?()
                }
            }
        }
        onStateChange?()
    }

    /// Observe `NSApplication.didBecomeActiveNotification` to refresh & hot-mount on return from System Settings.
    public func startObservingActivation(center: NotificationCenter = .default) {
        stopObservingActivation()
        observedCenter = center
        isObservingActivation = true
        activationObserver = center.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.onDidBecomeActive?()
                self.preflight()
            }
        }
    }

    public func stopObservingActivation() {
        if let obs = activationObserver, let center = observedCenter { center.removeObserver(obs) }
        activationObserver = nil; observedCenter = nil; isObservingActivation = false
    }

    /// Gate a user-initiated feature behind a gentle single-item Pre-Prompt when not yet enabled/acknowledged.
    @discardableResult
    public func requestAccessIfNeeded(for kind: FlxPermissionKind, requireEnabledStatus: Bool = false, onProceed: @escaping @MainActor () -> Void) -> Bool {
        let current = status(for: kind)
        if requireEnabledStatus ? (current == .enabled) : (current == .enabled || isAcknowledged(kind)) {
            onProceed(); return true
        }
        activePrePrompt = kind; pendingConfirmAction = onProceed; onStateChange?()
        return false
    }

    /// User tapped "Enable Now": mark acknowledged and execute the gated action.
    public func confirmPrePrompt() {
        guard let kind = activePrePrompt else { return }
        let action = pendingConfirmAction
        activePrePrompt = nil; pendingConfirmAction = nil
        dismissedMask &= ~kind.bitMask; acknowledgedMask |= kind.bitMask
        var saved: [String] = []
        for k in FlxPermissionKind.allCases where isAcknowledged(k) { saved.append(k.key) }
        defaults.set(saved, forKey: Self.acknowledgedDefaultsKey)
        onStateChange?(); action?()
    }

    /// User tapped "Not Now": close immediately with ZERO system calls or Settings jumps.
    public func dismissPrePrompt() {
        guard let kind = activePrePrompt else { return }
        activePrePrompt = nil; pendingConfirmAction = nil
        dismissedMask |= kind.bitMask; onStateChange?()
    }

    public func registerPendingHotMount(for kind: FlxPermissionKind, action: @escaping @MainActor () -> Void) {
        pendingHotMountKind = kind; pendingHotMountAction = action
    }

    /// Open the exact macOS System Settings sub-pane with strict allowlist & safe fallback.
    @discardableResult
    public func openSystemSettings(for kind: FlxPermissionKind) -> Bool {
        if let primary = FlxPermissionDeepLink.validatedURL(kind.primarySettingsDeepLink), openURL(primary) { return true }
        if let fallback = FlxPermissionDeepLink.validatedURL(kind.fallbackSettingsDeepLink), openURL(fallback) { return true }
        return false
    }

    @discardableResult
    public func openValidatedDeepLink(_ raw: String) -> Bool {
        guard let url = FlxPermissionDeepLink.validatedURL(raw) else { return false }
        return openURL(url)
    }
}

/// AppViewModel integration for `sovereign.permissions.v1` (strictly read-only on startup).
@MainActor
public extension AppViewModel {
    func startPermissionCenter(notificationCenter: NotificationCenter = .default) {
        permissionCenter.updateProbe(makeLivePermissionProbe())
        permissionCenter.onDidBecomeActive = { [weak self] in
            guard let self else { return }
            self.syncLaunchAtLoginStatus()
            self.permissionCenter.updateProbe(self.makeLivePermissionProbe())
        }
        permissionCenter.onHotMount = { [weak self] kind in
            if kind == .launchAtLogin { self?.syncLaunchAtLoginStatus() }
        }
        permissionCenter.preflight()
        permissionCenter.startObservingActivation(center: notificationCenter)
    }

    func stopPermissionCenter() { permissionCenter.stopObservingActivation() }

    func refreshPermissions() {
        syncLaunchAtLoginStatus()
        permissionCenter.updateProbe(makeLivePermissionProbe())
        permissionCenter.preflight()
    }

    func requestMasterSwitchFromUI(_ enable: Bool) {
        if !enable { applyMasterSwitchFromUI(false); return }
        refreshPermissions()
        permissionCenter.requestAccessIfNeeded(for: .networkTakeover) { [weak self] in
            self?.applyMasterSwitchFromUI(true)
        }
    }

    private func applyMasterSwitchFromUI(_ enable: Bool) {
        Task {
            await setMasterSwitch(enable)
            refreshPermissions()
        }
    }

    func requestLaunchAtLoginFromUI(_ enable: Bool) {
        guard enable else { setLaunchAtLogin(false); refreshPermissions(); return }
        refreshPermissions()
        permissionCenter.requestAccessIfNeeded(for: .launchAtLogin) { [weak self] in
            guard let self else { return }
            self.setLaunchAtLogin(true)
            self.refreshPermissions()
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
            } else {
                action()
            }
        }
    }

    internal func makeLivePermissionProbe() -> FlxPermissionProbe {
        let sysProxyOn = isSysProxyEnabled
        let fwStatus = firewallDiagnosis?.status
        let hasPeers = !trustedPeers.isEmpty || !meshPeers.isEmpty
        let loginManager = launchAtLoginManager
        let localNetStatus: FlxPermissionStatus = (fwStatus == .blocked)
            ? .notEnabled
            : ((fwStatus == .open || hasPeers) ? .enabled : .optional)
        return { kind in
            FlxPermissionCenter.probeLive(kind, sysProxyOn: sysProxyOn, localNet: localNetStatus, loginManager: loginManager)
        }
    }
}
