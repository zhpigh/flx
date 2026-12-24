// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Settings navigation sections:
/// V1 pushed Settings displays the 6 V1 tabs (`general`, `openAccess`, `permissions`, `activityLog`, `advanced`, `about`);
/// legacy V2 sections (`proxyRouting`, `mesh`, `aiModels`, `feedback`) remain cleanly gated in code.
public enum SettingsSection: String, CaseIterable, Identifiable, Equatable, Sendable {
    case general
    case openAccess
    case proxyRouting
    case mesh
    case aiModels
    case permissions
    case activityLog
    case feedback
    case advanced
    case about

    /// Exact 6 V1 Settings tabs (`通用`, `开放接入`, `系统权限`, `操作日志`, `高级`, `关于`).
    public static let v1Sections: [SettingsSection] = [
        .general, .openAccess, .permissions, .activityLog, .advanced, .about
    ]

    public var id: String { rawValue }

    public var titleKey: String {
        switch self {
        case .general: return "iceberg.nav.general"
        case .openAccess: return "v1.settings.nav.open_access"
        case .proxyRouting: return "settings.nav.proxy_routing"
        case .mesh: return "settings.nav.mesh"
        case .aiModels: return "iceberg.nav.brain"
        case .permissions: return "iceberg.nav.permissions"
        case .activityLog: return "settings.nav.activity_log"
        case .feedback: return "iceberg.nav.feedback"
        case .advanced: return "iceberg.nav.advanced"
        case .about: return "v1.settings.nav.about"
        }
    }

    public var fallbackLabel: String {
        switch self {
        case .general: return "通用"
        case .openAccess: return "开放接入"
        case .proxyRouting: return "代理与分流"
        case .mesh: return "设备组网"
        case .aiModels: return "AI与模型"
        case .permissions: return "系统权限"
        case .activityLog: return "操作日志"
        case .feedback: return "反馈"
        case .advanced: return "高级"
        case .about: return "关于"
        }
    }

    public var symbolName: String {
        switch self {
        case .general: return "gearshape"
        case .openAccess: return "terminal"
        case .proxyRouting: return "arrow.triangle.branch"
        case .mesh: return "laptopcomputer.and.iphone"
        case .aiModels: return "sparkles"
        case .permissions: return "shield"
        case .activityLog: return "clock.arrow.circlepath"
        case .feedback: return "bubble.left"
        case .advanced: return "wrench"
        case .about: return "info.circle"
        }
    }
}

/// Pushed full-window Settings navigation & external deep-link helpers on `AppViewModel`.
@MainActor
public extension AppViewModel {
    var visibleSettingsSections: [SettingsSection] {
        v1State.releaseScope == .v1 ? SettingsSection.v1Sections : SettingsSection.allCases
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

    /// Push full-window Settings screen in V1 (or focus Settings window in V2) directly at `section`
    /// without mutating the underlying primary page.
    func openSettings(section: SettingsSection = .general, showAuditLog: Bool = false) {
        if liveConnState.isSheetPresented { closeLiveConnectionsSheet() }
        var target: SettingsSection = showAuditLog ? .activityLog : section
        if v1State.releaseScope == .v1 && !SettingsSection.v1Sections.contains(target) {
            target = (target == .aiModels) ? .openAccess : .general
        }
        icebergState.isSettingsWindowPresented = true
        icebergState.settingsWindowOpenNonce &+= 1
        v1State.isSettingsPushed = true
        selectSettingsSection(target)
        v1State.notifyChange()
        if v1State.releaseScope != .v1 {
            icebergState.onOpenSettingsWindow?()
        }
    }

    func closeSettingsWindow() {
        v1State.isSettingsPushed = false
        icebergState.isSettingsWindowPresented = false
        v1State.notifyChange()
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

    /// Human-surfaced L3 specs in Settings -> Advanced (Wave 78: kill switch only; low-level engineer knobs live in `⌘K` / MCP).
    var advancedOnlyL3Specs: [IcebergCapabilitySpec] {
        icebergState.specs.filter { $0.key == "safety.kill_switch" }
    }
}
