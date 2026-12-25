// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Pushed Full-Window Settings for iPadOS (6 V1 tabs: General / Open Access / Permissions / Logs / Advanced / About).
public struct FlxIosPushedSettingsView: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette
    @Binding private var selectedTab: FlxV1SettingsTab
    private let onBack: () -> Void

    public init(
        themeStore: FlxIosThemeStore,
        wave3031Store: FlxIosWave3031Store,
        v1Store: FlxIosV1Store,
        palette: FlxIosPalette,
        selectedTab: Binding<FlxV1SettingsTab>,
        onBack: @escaping () -> Void
    ) {
        self.themeStore = themeStore
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.palette = palette
        self._selectedTab = selectedTab
        self.onBack = onBack
    }

    public var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Button("Back", action: onBack)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 12)

                ForEach(FlxV1SettingsTab.allCases) { tab in
                    Button(FlxIosV1SettingsTabTitle.title(for: tab, locale: Locale.preferredLanguages.first ?? "en")) { selectedTab = tab }
                        .font(.system(size: 13, weight: selectedTab == tab ? .semibold : .regular))
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .foregroundColor(selectedTab == tab ? palette.textPrimary.color : palette.textSecondary.color)
                        .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
                        .padding(.horizontal, 10)
                        .background(selectedTab == tab ? palette.bgSidebarActive.color : Color.clear)
                        .clipShape(RoundedRectangle(cornerRadius: 7))
                        .buttonStyle(.plain)
                }
                Spacer()
            }
            .padding(.horizontal, 8)
            .frame(width: FlxMobileMetrics.ipadSettingsSidebarWidthPt)
            .background(palette.bgSidebar.color)

            Rectangle()
                .fill(palette.borderHairline.color)
                .frame(width: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale))

            FlxIosSettingsTabDetail(
                themeStore: themeStore,
                wave3031Store: wave3031Store,
                v1Store: v1Store,
                palette: palette,
                tab: selectedTab
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(palette.bgCanvas.color)
        }
    }
}

private enum FlxIosV1SettingsTabTitle {
    static func title(for tab: FlxV1SettingsTab, locale: String) -> String {
        let i18n = FlxIosDynamicI18n.shared
        switch tab {
        case .general: return i18n.translate(zh: "通用", en: "General", locale: locale)
        case .openAccess: return i18n.translate(zh: "开放接入", en: "Open Access", locale: locale)
        case .permissions: return i18n.translate(zh: "系统权限", en: "Permissions", locale: locale)
        case .logs: return i18n.translate(zh: "操作日志", en: "Activity Log", locale: locale)
        case .advanced: return i18n.translate(zh: "高级", en: "Advanced", locale: locale)
        case .about: return i18n.translate(zh: "关于", en: "About", locale: locale)
        }
    }
}

/// Mobile Settings list switching among the 6 V1 settings sections.
public struct FlxIosSettingsMobileList: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette
    @Binding private var selectedTab: FlxV1SettingsTab

    public init(
        themeStore: FlxIosThemeStore,
        wave3031Store: FlxIosWave3031Store,
        v1Store: FlxIosV1Store,
        palette: FlxIosPalette,
        selectedTab: Binding<FlxV1SettingsTab>
    ) {
        self.themeStore = themeStore
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.palette = palette
        self._selectedTab = selectedTab
    }

    public var body: some View {
        VStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(FlxV1SettingsTab.allCases) { tab in
                        Button(FlxIosV1SettingsTabTitle.title(for: tab, locale: Locale.preferredLanguages.first ?? "en")) { selectedTab = tab }
                            .font(.system(size: 12, weight: selectedTab == tab ? .semibold : .regular))
                            .lineLimit(1)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 40)
                            .background(selectedTab == tab ? palette.bgSegActive.color : palette.bgTrack.color)
                            .foregroundColor(palette.textPrimary.color)
                            .clipShape(Capsule())
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
            }
            FlxIosSettingsTabDetail(
                themeStore: themeStore,
                wave3031Store: wave3031Store,
                v1Store: v1Store,
                palette: palette,
                tab: selectedTab
            )
        }
        .background(palette.bgCanvas.color)
    }
}

public struct FlxIosSettingsTabDetail: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette
    private let tab: FlxV1SettingsTab

    public init(
        themeStore: FlxIosThemeStore,
        wave3031Store: FlxIosWave3031Store,
        v1Store: FlxIosV1Store,
        palette: FlxIosPalette,
        tab: FlxV1SettingsTab
    ) {
        self.themeStore = themeStore
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.palette = palette
        self.tab = tab
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                switch tab {
                case .general:
                    let activeLocale = Locale.preferredLanguages.first ?? "en"
                    Text(FlxIosDynamicI18n.shared.translate(zh: "外观", en: "Appearance", locale: activeLocale))
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    HStack(spacing: 6) {
                        ForEach(FlxThemeId.allCases) { tid in
                            Button(tid.displayLabel(locale: activeLocale)) { themeStore.select(tid) }
                                .font(.system(size: 13, weight: .medium))
                                .lineLimit(1)
                                .minimumScaleFactor(0.78)
                                .padding(.horizontal, 6)
                                .frame(maxWidth: .infinity, minHeight: 40)
                                .background(themeStore.preference == tid ? palette.bgSegActive.color : palette.bgTrack.color)
                                .foregroundColor(palette.textPrimary.color)
                                .clipShape(RoundedRectangle(cornerRadius: 7))
                                .accessibilityLabel(tid.tooltip(locale: activeLocale))
                        }
                    }
                    Text("Subscription Fetch Options (fetch_via & user_agent)")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    HStack(spacing: 6) {
                        ForEach(FlxSubFetchVia.allCases) { via in
                            Button(via.rawValue) { v1Store.subFetchVia = via }
                                .font(.system(size: 13, weight: .medium))
                                .lineLimit(1)
                                .minimumScaleFactor(0.78)
                                .padding(.horizontal, 6)
                                .frame(maxWidth: .infinity, minHeight: 40)
                                .background(v1Store.subFetchVia == via ? palette.bgSegActive.color : palette.bgTrack.color)
                                .foregroundColor(palette.textPrimary.color)
                                .clipShape(RoundedRectangle(cornerRadius: 7))
                        }
                    }
                    HStack(spacing: 6) {
                        ForEach(FlxSubUserAgent.allCases) { ua in
                            Button(ua.rawValue) { v1Store.subUserAgent = ua }
                                .font(.system(size: 13, weight: .medium))
                                .lineLimit(1)
                                .minimumScaleFactor(0.78)
                                .padding(.horizontal, 6)
                                .frame(maxWidth: .infinity, minHeight: 40)
                                .background(v1Store.subUserAgent == ua ? palette.bgSegActive.color : palette.bgTrack.color)
                                .foregroundColor(palette.textPrimary.color)
                                .clipShape(RoundedRectangle(cornerRadius: 7))
                        }
                    }

                case .openAccess:
                    Text("Open Access (HTTP MCP Only · Mobile Sandbox)")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    Toggle("Enable HTTP MCP (port \(v1Store.openAccess.httpPort))", isOn: $v1Store.openAccess.httpEnabled)
                        .font(.system(size: 13))
                    ForEach(wave3031Store.circles) { circle in
                        let allowed = v1Store.openAccess.httpLanCircles.contains(circle.circleId)
                        Button("\(allowed ? "[x]" : "[ ]") Allow LAN Circle: \(circle.displayName)") {
                            v1Store.toggleOpenAccessLanCircle(circle.circleId)
                        }
                        .font(.system(size: 13))
                        .foregroundColor(palette.textPrimary.color)
                    }
                    Text("Shortcuts & URL Schemes: \(v1Store.openAccess.urlSchemes.joined(separator: " | "))")
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundColor(palette.textSecondary.color)

                case .permissions:
                    Text("iOS / iPadOS System Permissions")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    ForEach(v1Store.permissions) { perm in
                        VStack(alignment: .leading, spacing: 3) {
                            Text("\(perm.title) (\(perm.technicalKey))")
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundColor(palette.textPrimary.color)
                            Text(perm.detail)
                                .font(.system(size: 11.5))
                                .foregroundColor(palette.textSecondary.color)
                        }
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(palette.bgElevated.color)
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.borderHairline.color, lineWidth: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale)))
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                    }

                case .logs:
                    Text("Audit Ledger")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    Text("Immutable human & AI state mutations with privacy redaction.")
                        .font(.system(size: 12))
                        .foregroundColor(palette.textSecondary.color)

                case .advanced:
                    Text("Local Encrypted Backup (.flxbackup)")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    HStack(spacing: 8) {
                        Button("Export .flxbackup") {
                            v1Store.backup.lastExportFilename = "flx-backup.flxbackup"
                        }
                        .frame(maxWidth: .infinity, minHeight: 40)
                        .background(palette.accent.color)
                        .foregroundColor(palette.accentContrast.color)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        Button("Import .flxbackup") {
                            v1Store.backup.lastImportStatus = "UIDocumentPicker ready"
                        }
                        .frame(maxWidth: .infinity, minHeight: 40)
                        .background(palette.bgElevated.color)
                        .foregroundColor(palette.textPrimary.color)
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.borderHairline.color, lineWidth: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale)))
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                    Text("Traffic takeover always uses NEPacketTunnelProvider VPN on iOS/iPadOS.")
                        .font(.system(size: 11.5))
                        .foregroundColor(palette.textMuted.color)

                case .about:
                    Text("flx · v1.0.0 (iOS / iPadOS)")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    Text("Apache-2.0 · Sovereign Cross-Platform Proxy & Private Mesh")
                        .font(.system(size: 12))
                        .foregroundColor(palette.textSecondary.color)
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
    }
}
#endif
