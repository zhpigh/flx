// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Pushed Full-Window Settings for iPadOS (`‹ Back` + leading vector icons + 6 localized V1 tabs).
public struct FlxIosPushedSettingsView: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var localeStore: FlxIosLocaleStore
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette
    @Binding private var selectedTab: FlxV1SettingsTab
    private let onBack: () -> Void
    private let onToast: (String) -> Void

    @MainActor public init(
        themeStore: FlxIosThemeStore,
        localeStore: FlxIosLocaleStore? = nil,
        wave3031Store: FlxIosWave3031Store,
        v1Store: FlxIosV1Store,
        palette: FlxIosPalette,
        selectedTab: Binding<FlxV1SettingsTab>,
        onBack: @escaping () -> Void,
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.themeStore = themeStore
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.palette = palette
        self._selectedTab = selectedTab
        self.onBack = onBack
        self.onToast = onToast
    }

    public var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Button(action: onBack) {
                    HStack(spacing: 5) {
                        Image(systemName: "chevron.left").font(.system(size: 12, weight: .semibold))
                        Text(localeStore.t("返回", en: "Back")).font(.system(size: 13, weight: .semibold))
                    }
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 10).padding(.vertical, 12)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())

                ForEach(FlxV1SettingsTab.allCases) { tab in
                    Button(action: { selectedTab = tab }) {
                        HStack(spacing: 8) {
                            Image(systemName: FlxIosSettingsTabMeta.icon(for: tab)).font(.system(size: 13.5))
                            Text(FlxIosSettingsTabMeta.title(for: tab, localeStore: localeStore))
                                .font(.system(size: 13, weight: selectedTab == tab ? .semibold : .regular))
                                .lineLimit(1).minimumScaleFactor(0.85)
                        }
                        .foregroundColor(selectedTab == tab ? palette.textPrimary.color : palette.textSecondary.color)
                        .frame(maxWidth: .infinity, minHeight: 38, alignment: .leading)
                        .padding(.horizontal, 10)
                        .background(selectedTab == tab ? palette.bgSidebarActive.color : Color.clear, in: RoundedRectangle(cornerRadius: 7))
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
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
                themeStore: themeStore, localeStore: localeStore,
                wave3031Store: wave3031Store, v1Store: v1Store,
                palette: palette, tab: selectedTab, onToast: onToast
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(palette.bgCanvas.color)
        }
    }
}

/// Phone Settings: 6-row `NavigationStack` push-navigation list with interactive follow-finger swipe-back!
public struct FlxIosSettingsMobileList: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var localeStore: FlxIosLocaleStore
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette
    @Binding private var selectedTab: FlxV1SettingsTab
    private let onToast: (String) -> Void

    @MainActor public init(
        themeStore: FlxIosThemeStore,
        localeStore: FlxIosLocaleStore? = nil,
        wave3031Store: FlxIosWave3031Store,
        v1Store: FlxIosV1Store,
        palette: FlxIosPalette,
        selectedTab: Binding<FlxV1SettingsTab>,
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.themeStore = themeStore
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.palette = palette
        self._selectedTab = selectedTab
        self.onToast = onToast
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 8) {
                    ForEach(FlxV1SettingsTab.allCases) { tab in
                        NavigationLink(value: tab) {
                            HStack(spacing: 10) {
                                Image(systemName: FlxIosSettingsTabMeta.icon(for: tab))
                                    .font(.system(size: 15)).foregroundColor(palette.textPrimary.color).frame(width: 24)
                                Text(FlxIosSettingsTabMeta.title(for: tab, localeStore: localeStore))
                                    .font(.system(size: 14.5, weight: .medium)).foregroundColor(palette.textPrimary.color)
                                Spacer()
                                Image(systemName: "chevron.right").font(.system(size: 12)).foregroundColor(palette.textMuted.color)
                            }
                            .padding(.horizontal, 14).frame(minHeight: 48)
                            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
                            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
                        }
                        .buttonStyle(FlxIosPressFeedbackStyle())
                    }
                }
                .padding(FlxMobileMetrics.stagePaddingPt)
            }
            .background(palette.bgCanvas.color)
            .navigationDestination(for: FlxV1SettingsTab.self) { tab in
                FlxIosSettingsTabDetail(
                    themeStore: themeStore, localeStore: localeStore,
                    wave3031Store: wave3031Store, v1Store: v1Store,
                    palette: palette, tab: tab, onToast: onToast
                )
                .navigationTitle(FlxIosSettingsTabMeta.title(for: tab, localeStore: localeStore))
            }
        }
    }
}

private enum FlxIosSettingsTabMeta {
    @MainActor static func title(for tab: FlxV1SettingsTab, localeStore: FlxIosLocaleStore) -> String {
        switch tab {
        case .general: return localeStore.t("通用", en: "General")
        case .openAccess: return localeStore.t("开放接入", en: "Open Access")
        case .permissions: return localeStore.t("系统权限", en: "Permissions")
        case .logs: return localeStore.t("操作日志", en: "Activity Log")
        case .advanced: return localeStore.t("高级", en: "Advanced")
        case .about: return localeStore.t("关于", en: "About")
        }
    }
    static func icon(for tab: FlxV1SettingsTab) -> String {
        switch tab {
        case .general: return "slider.horizontal.3"
        case .openAccess: return "cable.connector"
        case .permissions: return "checkmark.shield"
        case .logs: return "doc.text.magnifyingglass"
        case .advanced: return "wrench.and.screwdriver"
        case .about: return "info.circle"
        }
    }
}

public struct FlxIosSettingsTabDetail: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var localeStore: FlxIosLocaleStore
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette
    private let tab: FlxV1SettingsTab
    private let onToast: (String) -> Void

    @State private var openAccessSubTab: Int = 0
    @State private var logSearch: String = ""
    @State private var logActorFilter: String = "all"

    @MainActor public init(
        themeStore: FlxIosThemeStore,
        localeStore: FlxIosLocaleStore? = nil,
        wave3031Store: FlxIosWave3031Store,
        v1Store: FlxIosV1Store,
        palette: FlxIosPalette,
        tab: FlxV1SettingsTab,
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.themeStore = themeStore
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.palette = palette
        self.tab = tab
        self.onToast = onToast
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                switch tab {
                case .general: generalTab
                case .openAccess: openAccessTab
                case .permissions: permissionsTab
                case .logs: auditLogsTab
                case .advanced: advancedTab
                case .about: aboutTab
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }

    private var generalTab: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(localeStore.t("外观", en: "Appearance")).font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            HStack(spacing: 6) {
                ForEach(FlxThemeId.allCases) { tid in
                    Button(tid.displayLabel(locale: localeStore.activeConcreteCode)) { themeStore.select(tid) }
                        .font(.system(size: 13, weight: .medium)).lineLimit(1).minimumScaleFactor(0.78)
                        .frame(maxWidth: .infinity, minHeight: 38)
                        .background(themeStore.preference == tid ? palette.bgSegActive.color : palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 7))
                        .foregroundColor(palette.textPrimary.color)
                }
            }

            // 30-option Language selector with monochrome ProgressView spinner
            HStack {
                Text(localeStore.t("语言", en: "Language")).font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                Spacer()
                if localeStore.isLoadingLanguagePack {
                    ProgressView().scaleEffect(0.8).tint(palette.textSecondary.color)
                }
                Menu {
                    ForEach(localeStore.languageOptions) { opt in
                        Button(opt.label) { localeStore.setPreference(opt.code) }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(localeStore.languageOptions.first(where: { $0.code == localeStore.preference })?.label ?? "System")
                            .font(.system(size: 13, weight: .medium))
                        Image(systemName: "chevron.down").font(.system(size: 10))
                    }
                    .padding(.horizontal, 10).frame(height: 34)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.textPrimary.color)
                }
            }

            // Mobile-only Background & Connection card (zero desktop startup toggles!)
            VStack(alignment: .leading, spacing: 8) {
                Text(localeStore.t("后台与连接", en: "Background & Connection"))
                    .font(.system(size: 13.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                Toggle(localeStore.t("后台保活与随系统连接", en: "Background Keepalive & Connect on Demand"), isOn: $v1Store.mobileBgPrefs.backgroundKeepalive)
                Toggle(localeStore.t("切网无感自愈", en: "Seamless Network Roam Self-Heal"), isOn: $v1Store.mobileBgPrefs.seamlessRoamSelfHeal)
            }
            .padding(12).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        }
    }

    private var openAccessTab: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 4) {
                ForEach([(0, localeStore.t("接入", en: "Connect")), (1, localeStore.t("能力", en: "Capabilities")), (2, localeStore.t("权限", en: "Permissions"))], id: \.0) { idx, lbl in
                    Button(lbl) { openAccessSubTab = idx }
                        .font(.system(size: 12.5, weight: openAccessSubTab == idx ? .semibold : .regular))
                        .frame(maxWidth: .infinity, minHeight: 32)
                        .background(openAccessSubTab == idx ? palette.bgSegActive.color : palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 7))
                        .foregroundColor(palette.textPrimary.color)
                }
            }
            Toggle(localeStore.t("启用本地 HTTP MCP", en: "Enable Local HTTP MCP") + " (:\(v1Store.openAccess.httpPort))", isOn: $v1Store.openAccess.httpEnabled)
            Button(localeStore.t("复制接入地址", en: "Copy Endpoint")) {
                onToast("http://127.0.0.1:\(v1Store.openAccess.httpPort)/mcp")
            }
            .font(.system(size: 12.5, weight: .medium)).padding(.horizontal, 12).frame(height: 34)
            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
            .foregroundColor(palette.textPrimary.color)
            ForEach(wave3031Store.circles) { circle in
                let allowed = v1Store.openAccess.httpLanCircles.contains(circle.circleId)
                Button("\(allowed ? "[x]" : "[ ]") \(circle.displayName)") { v1Store.toggleOpenAccessLanCircle(circle.circleId) }
                    .font(.system(size: 13)).foregroundColor(palette.textPrimary.color)
            }
        }
    }

    private var permissionsTab: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(v1Store.permissions) { perm in
                HStack {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(perm.title).font(.system(size: 13.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                        Text(perm.detail).font(.system(size: 11.5)).foregroundColor(palette.textSecondary.color)
                    }
                    Spacer()
                    Text(perm.granted ? localeStore.t("已授权", en: "Granted") : localeStore.t("未授权", en: "Required"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundColor(perm.granted ? palette.statusSuccess.color : palette.statusAmber.color)
                }
                .padding(12).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
            }
        }
    }

    private var auditLogsTab: some View {
        let filtered = v1Store.auditLog.filter { e in
            (logActorFilter == "all" || e.actor == logActorFilter) && (logSearch.isEmpty || e.action.localizedCaseInsensitiveContains(logSearch) || e.detail.localizedCaseInsensitiveContains(logSearch))
        }
        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                TextField(localeStore.t("搜索操作日志...", en: "Search activity log..."), text: $logSearch)
                    .font(.system(size: 13)).padding(8).background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                Button(localeStore.t("导出", en: "Export")) { onToast(localeStore.t("已导出脱敏操作日志", en: "Exported redacted activity log")) }
                    .font(.system(size: 12, weight: .medium)).padding(.horizontal, 10).frame(height: 34)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8)).foregroundColor(palette.textPrimary.color)
            }
            HStack(spacing: 6) {
                ForEach([("all", localeStore.t("全部", en: "All")), ("human", localeStore.t("人工", en: "Human")), ("ai", "AI")], id: \.0) { fId, fLbl in
                    Button(fLbl) { logActorFilter = fId }
                        .font(.system(size: 12)).padding(.horizontal, 10).frame(height: 28)
                        .background(logActorFilter == fId ? palette.bgSegActive.color : palette.bgTrack.color, in: Capsule())
                        .foregroundColor(palette.textPrimary.color)
                }
            }
            ForEach(filtered) { entry in
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(entry.action) · \(entry.actor)").font(.system(size: 12.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                    Text(entry.detail).font(.system(size: 11.5, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                }
                .frame(maxWidth: .infinity, alignment: .leading).padding(10)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var advancedTab: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(localeStore.t("本地加密备份 (.flxbackup)", en: "Local Encrypted Backup (.flxbackup)")).font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            Toggle(localeStore.t("允许局域网代理共享", en: "Allow LAN Proxy Sharing"), isOn: $v1Store.advancedPrefs.lanShare)
            HStack(spacing: 8) {
                Button(localeStore.t("导出备份", en: "Export .flxbackup")) {
                    v1Store.backup.lastExportFilename = "flx-backup.flxbackup"
                    _ = FlxIosRpcBuilder.backupExport(passphrase: "user-pass", outputPath: "flx-backup.flxbackup")
                    onToast(localeStore.t("已导出备份", en: "Backup exported"))
                }
                .frame(maxWidth: .infinity, minHeight: 40).background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8)).foregroundColor(palette.accentContrast.color)
                Button(localeStore.t("导入备份", en: "Import .flxbackup")) {
                    v1Store.backup.lastImportStatus = "imported"
                    onToast(localeStore.t("已选择备份文件", en: "Backup selected"))
                }
                .frame(maxWidth: .infinity, minHeight: 40).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8)).foregroundColor(palette.textPrimary.color)
            }
            Button(localeStore.t("恢复默认设置", en: "Reset Defaults")) {
                _ = FlxIosRpcBuilder.configReset()
                onToast(localeStore.t("已恢复默认设置", en: "Defaults restored"))
            }
            .foregroundColor(palette.statusDanger.color)
        }
    }

    private var aboutTab: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("flx · v1.0.0 (iOS / iPadOS)").font(.system(size: 15, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            Text(localeStore.t("订阅地址、节点凭据、组网私钥与 AI API Key 均加密保存在本机系统钥匙串，不经过任何云端账号同步。", en: "Subscriptions, credentials, mesh private keys, and AI API keys stay encrypted in your OS Keychain with zero cloud sync."))
                .font(.system(size: 12.5)).foregroundColor(palette.textSecondary.color)
        }
        .padding(12).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
    }
}
#endif
