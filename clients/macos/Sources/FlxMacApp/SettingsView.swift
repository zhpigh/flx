// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 4 (`Settings`): Clean calm settings cards (`12 pt` radius, `0.5 pt` hairline border):
/// - General card: strictly 3 Appearance options (`System | Light | Dark`) + Language menu
/// - Collapsed-by-default `DisclosureGroup` (`Advanced`) tucking away local proxy port & takeover internals
struct SettingsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var showSavedIndicator: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var localeBinding: Binding<String> {
        Binding(
            get: { localeStore.preference },
            set: { next in
                Task {
                    await viewModel.setLocalePreference(next)
                    flashSavedBadge()
                }
            }
        )
    }

    var body: AnyView {
        AnyView(ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 20) {
                HStack(alignment: .center) {
                    Text(localeStore.ui("settings.title"))
                        .font(.system(size: 22, weight: .semibold))
                        .tracking(-0.35)
                        .foregroundStyle(palette.textPrimary)

                    Spacer()

                    if showSavedIndicator {
                        HStack(spacing: 5) {
                            Image(systemName: "checkmark")
                                .font(.system(size: 10.5, weight: .semibold))
                                .foregroundStyle(palette.statusGreen)
                            Text(localeStore.ui("pair.done"))
                                .font(.system(size: 11.5, weight: .medium))
                                .foregroundStyle(palette.textSecondary)
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 24)
                        .background(palette.cardSurface, in: Capsule())
                        .overlay {
                            Capsule()
                                .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                        }
                    }
                }

                generalCard
                advancedCard
            }
            .frame(maxWidth: 660, alignment: .leading)
            .padding(.horizontal, 32)
            .padding(.vertical, 28)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(palette.stage)
        .onAppear {
            viewModel.syncLaunchAtLoginStatus()
        })
    }

    private var generalCard: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.ui("settings.general"))
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(palette.textSecondary)
                .padding(.leading, 4)

            VStack(spacing: 0) {
                themeRow
                hairlineDivider
                languageRow
                hairlineDivider
                launchAtLoginRow
                hairlineDivider
                autoRefreshRow
            }
            .craftElevatedCard(palette: palette, cornerRadius: 12)
        })
    }

    private var hairlineDivider: AnyView {
        AnyView(Rectangle()
            .fill(palette.hairline)
            .frame(height: 0.5)
            .padding(.horizontal, 16))
    }

    private var themeRow: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "circle.lefthalf.filled")
                    .font(.system(size: 13.5))
                    .foregroundStyle(palette.textSecondary)
                    .frame(width: 18)
                Text(localeStore.ui("prefs.theme"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
            }
            Spacer(minLength: 12)
            CraftSegmentedControl(
                options: ThemePreference.allCases,
                selection: themeController.preference,
                label: { localeStore.ui("prefs.theme.\($0.rawValue)") },
                palette: palette
            ) { pref in
                Task {
                    await viewModel.setThemePreference(pref)
                    flashSavedBadge()
                }
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 52))
    }

    private var languageRow: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "globe")
                    .font(.system(size: 13.5))
                    .foregroundStyle(palette.textSecondary)
                    .frame(width: 18)
                Text(localeStore.ui("prefs.language"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
            }
            Spacer(minLength: 12)
            Picker("", selection: localeBinding) {
                Text(localeStore.ui("prefs.language.follow_system", params: ["lang": localeStore.detectedSystemEndonym]))
                    .tag("system")
                Divider()
                ForEach(languageChoices) { entry in
                    Text(entry.endonym).tag(entry.code)
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)
            .frame(maxWidth: 200, alignment: .trailing)
        }
        .padding(.horizontal, 16)
        .frame(height: 48))
    }

    private var launchAtLoginRow: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .center, spacing: 12) {
                HStack(spacing: 8) {
                    Image(systemName: "power.circle")
                        .font(.system(size: 13.5))
                        .foregroundStyle(palette.textSecondary)
                        .frame(width: 18)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(localeStore.ui("settings.launch_at_login"))
                            .font(.system(size: 13, weight: .medium))
                            .foregroundStyle(palette.textPrimary)
                        Text(localeStore.ui("settings.launch_at_login_hint"))
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textTertiary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 12)
                CraftToggleSwitch(
                    isOn: viewModel.launchAtLoginEnabled,
                    activeColor: palette.accent,
                    palette: palette
                ) { next in
                    viewModel.setLaunchAtLogin(next)
                    if viewModel.launchAtLoginStatusMessage == nil { flashSavedBadge() }
                }
            }
            if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
                Text(statusMsg)
                    .font(.system(size: 11))
                    .foregroundStyle(palette.statusAmber)
                    .padding(.leading, 26)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 11))
    }

    private var autoRefreshRow: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "arrow.triangle.2.circlepath")
                    .font(.system(size: 13.5))
                    .foregroundStyle(palette.textSecondary)
                    .frame(width: 18)
                VStack(alignment: .leading, spacing: 2) {
                    Text(localeStore.ui("settings.auto_refresh_subs"))
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                    Text(localeStore.ui("settings.auto_refresh_subs_hint"))
                        .font(.system(size: 11))
                        .foregroundStyle(palette.textTertiary)
                        .lineLimit(1)
                }
            }
            Spacer(minLength: 12)
            CraftToggleSwitch(
                isOn: viewModel.autoRefreshSubscriptionsEnabled,
                activeColor: palette.accent,
                palette: palette
            ) { next in
                viewModel.setAutoRefreshSubscriptions(next)
                flashSavedBadge()
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 11))
    }

    private var advancedCard: AnyView {
        AnyView(DisclosureGroup(
            isExpanded: Binding(
                get: { viewModel.advancedExpanded },
                set: { viewModel.setAdvancedExpanded($0) }
            )
        ) {
            VStack(spacing: 0) {
                Rectangle().fill(palette.hairline).frame(height: 0.5).padding(.top, 10)
                HStack {
                    Text(localeStore.ui("settings.sysproxy_state"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                    Spacer()
                    HStack(spacing: 6) {
                        CraftStatusDot(color: viewModel.isSysProxyEnabled ? palette.statusGreen : palette.textTertiary, size: 6)
                        Text(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary)
                    }
                }
                .frame(height: 42)
                Rectangle().fill(palette.hairline).frame(height: 0.5)
                HStack {
                    Text(localeStore.ui("settings.local_proxy"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                    Spacer()
                    Text(viewModel.status?.mixedListen ?? "—")
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(palette.textSecondary)
                        .ltrTechnicalField()
                }
                .frame(height: 42)
            }
            .padding(.top, 2)
        } label: {
            HStack(spacing: 8) {
                Text(localeStore.ui("settings.advanced"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                Spacer()
                Text(localeStore.ui("settings.advanced_hint"))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textTertiary)
            }
            .contentShape(Rectangle())
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .craftElevatedCard(palette: palette, cornerRadius: 12))
    }

    private var languageChoices: [GlobalLocaleEntry] {
        var bundled = localeStore.entries.filter { $0.packFile != nil }
        let pref = localeStore.preference
        if pref.lowercased() != "system",
           !bundled.contains(where: { $0.code.caseInsensitiveCompare(pref) == .orderedSame }),
           let selectedEntry = localeStore.entry(for: pref) {
            bundled.insert(selectedEntry, at: 0)
        }
        return bundled
    }

    private func flashSavedBadge() {
        showSavedIndicator = true
        Task {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            await MainActor.run {
                showSavedIndicator = false
            }
        }
    }
}
