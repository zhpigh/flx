// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 3: Settings
/// - Appearance: ONLY 3 clean Apple-native options (`System | Light | Dark`)
/// - Language: Clean selector backed by 26 language packs / 200-locale searchable endonym popover
/// - Advanced (`DisclosureGroup`, collapsed by default): Repair Network, Local Proxy & Status, AI Activity
struct SettingsView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    @State private var isLanguagePopoverPresented: Bool = false

    var body: some View {
        let content = VStack(alignment: .leading, spacing: 16) {
            Text(localeStore.ui("settings.title"))
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(palette.textPrimary.swiftUIColor)

            generalCard
            advancedDisclosureCard

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)

        if isStaticSnapshot {
            content
        } else {
            ScrollView {
                content
            }
        }
    }

    // MARK: - General Preferences (Appearance + Language)

    private var generalCard: some View {
        VStack(spacing: 0) {
            // Appearance: 3 standard options only
            HStack(spacing: 12) {
                Text(localeStore.ui("prefs.theme"))
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)

                Spacer()

                HStack(spacing: 2) {
                    let selectedBg = palette.colorScheme == .dark
                        ? palette.bgRaised.swiftUIColor
                        : palette.bgElevated.swiftUIColor
                    ForEach(ThemePreference.allCases) { option in
                        let isSelected = themeController.preference == option
                        Button {
                            Task { await viewModel.setThemePreference(option) }
                        } label: {
                            Text(localeStore.ui("prefs.theme.\(option.rawValue)"))
                                .font(.system(size: 12.5, weight: isSelected ? .semibold : .regular))
                                .foregroundStyle(
                                    isSelected
                                        ? palette.textPrimary.swiftUIColor
                                        : palette.textSecondary.swiftUIColor
                                )
                                .padding(.horizontal, 14)
                                .frame(height: 28)
                                .background(
                                    RoundedRectangle(cornerRadius: 6)
                                        .fill(isSelected ? selectedBg : .clear)
                                )
                                .shadow(
                                    color: isSelected && palette.colorScheme == .light
                                        ? Color.black.opacity(0.06)
                                        : .clear,
                                    radius: 1.5,
                                    x: 0,
                                    y: 1
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(3)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)

            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)
                .padding(.leading, 16)

            // Language selector
            HStack(spacing: 12) {
                Text(localeStore.ui("prefs.language"))
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)

                Spacer()

                Button {
                    isLanguagePopoverPresented.toggle()
                } label: {
                    HStack(spacing: 6) {
                        Text(currentLanguageLabel)
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                        Image(systemName: "chevron.up.chevron.down")
                            .font(.system(size: 10.5, weight: .medium))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 30)
                    .background(
                        RoundedRectangle(cornerRadius: 7)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 7)
                            .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
                    )
                }
                .buttonStyle(.plain)
                .popover(isPresented: $isLanguagePopoverPresented, arrowEdge: .bottom) {
                    LanguagePopoverView(
                        viewModel: viewModel,
                        palette: palette,
                        isPresented: $isLanguagePopoverPresented
                    )
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    // MARK: - Collapsed Advanced DisclosureGroup

    private var advancedDisclosureCard: some View {
        let binding = Binding<Bool>(
            get: { viewModel.advancedExpanded },
            set: { viewModel.setAdvancedExpanded($0) }
        )
        return VStack(alignment: .leading, spacing: 0) {
            DisclosureGroup(isExpanded: binding) {
                VStack(alignment: .leading, spacing: 12) {
                    Rectangle()
                        .fill(palette.borderHairline.swiftUIColor)
                        .frame(height: 1)
                        .padding(.top, 6)

                    // 1. One-click network repair (heal.run)
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(localeStore.ui("settings.heal_btn"))
                                .font(.system(size: 13, weight: .medium))
                                .foregroundStyle(palette.textPrimary.swiftUIColor)
                            if let report = viewModel.lastHealReport {
                                Text(healSummary(report))
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(
                                        report.state.isVerifiedHealthy
                                            ? palette.statusSuccess.swiftUIColor
                                            : palette.statusAmber.swiftUIColor
                                    )
                            }
                        }
                        Spacer()
                        Button {
                            Task { await viewModel.runSelfHeal() }
                        } label: {
                            Text(localeStore.ui(viewModel.isHealing ? "settings.healing" : "settings.heal_btn"))
                                .font(.system(size: 12, weight: .medium))
                                .foregroundStyle(palette.accent.swiftUIColor)
                                .padding(.horizontal, 11)
                                .frame(height: 28)
                                .background(
                                    RoundedRectangle(cornerRadius: 6)
                                        .fill(palette.accentSubtle.swiftUIColor)
                                )
                        }
                        .buttonStyle(.plain)
                        .disabled(viewModel.isHealing)
                    }

                    Rectangle()
                        .fill(palette.borderHairline.swiftUIColor)
                        .frame(height: 1)

                    // 2. Local proxy port & system proxy state
                    HStack {
                        Text(localeStore.ui("settings.local_proxy"))
                            .font(.system(size: 12.5))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Spacer()
                        Text(viewModel.status?.mixedListen ?? "—")
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .ltrTechnicalField()
                    }

                    HStack {
                        Text(localeStore.ui("settings.sysproxy_state"))
                            .font(.system(size: 12.5))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Spacer()
                        Text(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"))
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(
                                viewModel.isSysProxyEnabled
                                    ? palette.statusSuccess.swiftUIColor
                                    : palette.textMuted.swiftUIColor
                            )
                    }

                    Rectangle()
                        .fill(palette.borderHairline.swiftUIColor)
                        .frame(height: 1)

                    // 3. AI Collaboration & Recent Activity
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Text(localeStore.ui("settings.ai_section"))
                                .font(.system(size: 12.5, weight: .medium))
                                .foregroundStyle(palette.textPrimary.swiftUIColor)
                            Spacer()
                            if viewModel.totalActiveAiGovernanceCount > 0 {
                                Button(localeStore.ui("ai.takeover")) {
                                    Task { await viewModel.preemptAiLeases() }
                                }
                                .buttonStyle(.plain)
                                .font(.system(size: 11.5, weight: .semibold))
                                .foregroundStyle(palette.statusAmber.swiftUIColor)
                            }
                        }

                        if viewModel.auditEntries.isEmpty {
                            Text(localeStore.ui("settings.audit_empty"))
                                .font(.system(size: 11.5))
                                .foregroundStyle(palette.textMuted.swiftUIColor)
                        } else {
                            ForEach(viewModel.auditEntries.suffix(5).reversed()) { entry in
                                HStack {
                                    Text(entry.stage)
                                        .font(.system(size: 11.5, design: .monospaced))
                                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                                        .ltrTechnicalField()
                                    Spacer()
                                    Text(entry.reason)
                                        .font(.system(size: 11.5))
                                        .foregroundStyle(palette.textMuted.swiftUIColor)
                                        .lineLimit(1)
                                }
                            }
                        }
                    }
                }
                .padding(.top, 4)
            } label: {
                Text(localeStore.ui("settings.advanced"))
                    .font(.system(size: 13.5, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
            }
            .tint(palette.textSecondary.swiftUIColor)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private var currentLanguageLabel: String {
        if localeStore.preference.lowercased() == "system" {
            return localeStore.ui(
                "prefs.language.follow_system",
                params: ["lang": localeStore.detectedSystemEndonym]
            )
        }
        return localeStore.entry(for: localeStore.preference)?.endonym ?? localeStore.preference
    }

    private func healSummary(_ report: HealReport) -> String {
        if report.state.isVerifiedHealthy {
            return localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
        }
        return localeStore.ui("settings.heal_fail")
    }
}
