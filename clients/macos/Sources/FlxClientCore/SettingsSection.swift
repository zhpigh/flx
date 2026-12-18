// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Standard macOS standalone Settings window 8-section single-level navigation:
/// 1. General -> 2. Proxy & Routing -> 3. Mesh Network -> 4. AI & Models
/// -> 5. System Permissions -> 6. Activity Log -> 7. Feedback -> 8. Advanced.
public enum SettingsSection: String, CaseIterable, Identifiable, Equatable, Sendable {
    case general
    case proxyRouting
    case mesh
    case aiModels
    case permissions
    case activityLog
    case feedback
    case advanced

    public var id: String { rawValue }

    public var titleKey: String {
        switch self {
        case .general: return "iceberg.nav.general"
        case .proxyRouting: return "settings.nav.proxy_routing"
        case .mesh: return "settings.nav.mesh"
        case .aiModels: return "iceberg.nav.brain"
        case .permissions: return "iceberg.nav.permissions"
        case .activityLog: return "settings.nav.activity_log"
        case .feedback: return "iceberg.nav.feedback"
        case .advanced: return "iceberg.nav.advanced"
        }
    }

    public var symbolName: String {
        switch self {
        case .general: return "gearshape"
        case .proxyRouting: return "arrow.triangle.branch"
        case .mesh: return "laptopcomputer.and.iphone"
        case .aiModels: return "sparkles"
        case .permissions: return "shield"
        case .activityLog: return "clock.arrow.circlepath"
        case .feedback: return "bubble.left"
        case .advanced: return "wrench"
        }
    }
}

/// Standalone Settings window navigation & external deep-link helpers on `AppViewModel`.
@MainActor
public extension AppViewModel {
    var visibleSettingsSections: [SettingsSection] {
        SettingsSection.allCases
    }

    var activeSettingsSection: SettingsSection {
        icebergState.activeSettingsSection
    }

    func selectSettingsSection(_ section: SettingsSection) {
        icebergState.activeSettingsSection = section
        icebergState.isAuditPanelExpanded = (section == .activityLog)
        if section == .advanced {
            setAdvancedExpanded(true)
        } else if section == .permissions {
            refreshPermissions()
        } else if section == .activityLog {
            Task { await self.refreshIcebergAudit() }
        } else if section == .mesh {
            Task {
                await self.fetchDevicesCollections()
                await self.fetchCircles()
            }
        }
        icebergState.notifyChange()
    }

    /// Backwards-compatible helper for toggling `advancedExpanded` flag.
    func toggleAdvancedSidebarSection() {
        icebergState.isAuditPanelExpanded = false
        if icebergState.activeSettingsSection == .advanced {
            setAdvancedExpanded(!advancedExpanded)
        } else {
            icebergState.activeSettingsSection = .advanced
            setAdvancedExpanded(true)
        }
        icebergState.notifyChange()
    }

    /// Open and focus the standalone macOS Settings window directly at `section`
    /// without mutating the main window's active primary page.
    func openSettings(section: SettingsSection = .general, showAuditLog: Bool = false) {
        if liveConnState.isSheetPresented { closeLiveConnectionsSheet() }
        let target: SettingsSection = showAuditLog ? .activityLog : section
        icebergState.isSettingsWindowPresented = true
        icebergState.settingsWindowOpenNonce &+= 1
        selectSettingsSection(target)
        icebergState.onOpenSettingsWindow?()
    }

    func closeSettingsWindow() {
        icebergState.isSettingsWindowPresented = false
        icebergState.notifyChange()
    }

    /// Single source of truth for the daemon's real active mixed proxy listen port.
    /// Returns `nil` when no live daemon `mixed_listen` address is present.
    var resolvedLiveListenPort: Int? {
        guard let raw = status?.mixedListen?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty,
              let colonIdx = raw.lastIndex(of: ":") else {
            return nil
        }
        let portStr = String(raw[raw.index(after: colonIdx)...])
        guard let port = Int(portStr), port > 0 && port <= 65535 else { return nil }
        return port
    }

    /// Single source of truth for displaying the active local proxy listen address.
    /// Prefers the live daemon `status.mixedListen` (e.g. `127.0.0.1:50528`); never
    /// shows a conflicting hardcoded `7890` alongside a live ephemeral listen port.
    var resolvedListenAddress: String {
        if let raw = status?.mixedListen?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty {
            return raw
        }
        if let overridePort = icebergState.overrides["inbound.mixed_port"]?.value.uint64Value,
           overridePort > 0 && overridePort <= 65535 {
            return "127.0.0.1:\(overridePort)"
        }
        if let effPort = icebergState.effective["inbound.mixed_port"]?.uint64Value,
           effPort > 0 && effPort <= 65535 {
            return "127.0.0.1:\(effPort)"
        }
        return "—"
    }

    /// Low-frequency L3 specs displayed in Settings -> Advanced (excludes specs owned by Proxy & Routing).
    var advancedOnlyL3Specs: [IcebergCapabilitySpec] {
        icebergState.specs.filter { $0.tier == .L3 && !IcebergBuiltinSchema.proxyRoutingSpecKeys.contains($0.key) }
    }
}
