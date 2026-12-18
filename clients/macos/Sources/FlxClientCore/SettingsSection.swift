// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Six-app unified 7-section fixed settings sidebar (`sovereign.dual-iceberg.v1` §1.1):
/// 1. General -> 2. AI & Models -> 3. Permissions -> 4. Feedback -> 5. Network & Routing
/// -> 6. Customized (shown ONLY when `customizedCount > 0`) -> 7. Advanced (default collapsed).
public enum SettingsSection: String, CaseIterable, Identifiable, Equatable, Sendable {
    case general
    case aiModels
    case permissions
    case feedback
    case product
    case customized
    case advanced

    public var id: String { rawValue }

    public var titleKey: String {
        switch self {
        case .general: return "iceberg.nav.general"
        case .aiModels: return "iceberg.nav.brain"
        case .permissions: return "iceberg.nav.permissions"
        case .feedback: return "iceberg.nav.feedback"
        case .product: return "settings.product_section"
        case .customized: return "iceberg.nav.customized"
        case .advanced: return "iceberg.nav.advanced"
        }
    }

    public var symbolName: String {
        switch self {
        case .general: return "gearshape"
        case .aiModels: return "sparkles"
        case .permissions: return "shield"
        case .feedback: return "bubble.left"
        case .product: return "arrow.triangle.branch"
        case .customized: return "slider.horizontal.3"
        case .advanced: return "wrench"
        }
    }
}

/// Settings sidebar navigation & external deep-link helpers on `AppViewModel`.
@MainActor
public extension AppViewModel {
    var visibleSettingsSections: [SettingsSection] {
        icebergState.visibleSettingsSections
    }

    var activeSettingsSection: SettingsSection {
        icebergState.activeSettingsSection
    }

    func selectSettingsSection(_ section: SettingsSection) {
        let target: SettingsSection = (section == .customized && !icebergState.hasCustomizedOverrides) ? .general : section
        icebergState.activeSettingsSection = target
        if target == .advanced {
            setAdvancedExpanded(true)
        } else if target == .permissions {
            refreshPermissions()
        }
        icebergState.notifyChange()
    }

    /// Sidebar click handler for the collapsible `Advanced` section (`sovereign.dual-iceberg.v1` §1.1):
    /// clicking when inactive activates & expands it; clicking again collapses/expands its sub-items.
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

    /// Deep-link directly from any page, menu, or `⌘K` palette into a specific Settings sidebar section.
    func openSettings(section: SettingsSection, showAuditLog: Bool = false) {
        selectPage(.settings)
        selectSettingsSection(section)
        if section == .advanced && showAuditLog {
            icebergState.isAuditPanelExpanded = true
            icebergState.notifyChange()
            Task { await self.refreshIcebergAudit() }
        }
    }
}
