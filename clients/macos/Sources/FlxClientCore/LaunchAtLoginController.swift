// SPDX-License-Identifier: Apache-2.0

import Foundation
import ServiceManagement

/// Normalized login-item registration state mapped from macOS `SMAppService.mainApp`.
public enum LaunchAtLoginState: Equatable, Sendable {
    case enabled
    case disabled
    case requiresApproval
}

/// Injectable interface around native `SMAppService.mainApp` (zero third-party dependencies).
public protocol LaunchAtLoginManaging: Sendable {
    func currentState() -> LaunchAtLoginState
    func setEnabled(_ enabled: Bool) throws
}

/// Real macOS native Launch-at-Login controller backed by `SMAppService.mainApp`.
public struct NativeLaunchAtLoginManager: LaunchAtLoginManaging {
    public init() {}

    public func currentState() -> LaunchAtLoginState {
        switch SMAppService.mainApp.status {
        case .enabled:
            return .enabled
        case .requiresApproval:
            return .requiresApproval
        case .notRegistered, .notFound:
            return .disabled
        @unknown default:
            return .disabled
        }
    }

    public func setEnabled(_ enabled: Bool) throws {
        if enabled {
            try SMAppService.mainApp.register()
        } else {
            try SMAppService.mainApp.unregister()
        }
    }
}

/// Local preference store for Wave 16B everyday ergonomics (auto-refresh subscriptions toggle).
public final class AutoRefreshPreferenceStore {
    public static let autoRefreshEnabledKey = "flx.macos.auto_refresh_subscriptions.v1"

    private let defaults: UserDefaults

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    public func loadAutoRefreshEnabled() -> Bool {
        if defaults.object(forKey: Self.autoRefreshEnabledKey) == nil {
            return true
        }
        return defaults.bool(forKey: Self.autoRefreshEnabledKey)
    }

    public func saveAutoRefreshEnabled(_ enabled: Bool) {
        defaults.set(enabled, forKey: Self.autoRefreshEnabledKey)
    }
}
