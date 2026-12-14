// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 3: Settings
/// Pure Apple-native macOS `Form.formStyle(.grouped)`:
/// - Section "General": Native segmented Appearance picker (System | Light | Dark) + native menu Language picker
/// - Section "Advanced": Native `DisclosureGroup` (collapsed by default) holding Repair Network,
///   Local Proxy Port, System Proxy State, and AI Activity & History.
struct SettingsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    private var themeBinding: Binding<ThemePreference> {
        Binding(
            get: { themeController.preference },
            set: { next in
                Task { await viewModel.setThemePreference(next) }
            }
        )
    }

    private var localeBinding: Binding<String> {
        Binding(
            get: { localeStore.preference },
            set: { next in
                Task { await viewModel.setLocalePreference(next) }
            }
        )
    }

    private var advancedBinding: Binding<Bool> {
        Binding(
            get: { viewModel.advancedExpanded },
            set: { viewModel.setAdvancedExpanded($0) }
        )
    }

    var body: some View {
        Form {
            Section(localeStore.ui("settings.general")) {
                Picker(localeStore.ui("prefs.theme"), selection: themeBinding) {
                    ForEach(ThemePreference.allCases) { option in
                        Text(localeStore.ui("prefs.theme.\(option.rawValue)"))
                            .tag(option)
                    }
                }
                .pickerStyle(.segmented)

                Picker(localeStore.ui("prefs.language"), selection: localeBinding) {
                    Text(
                        localeStore.ui(
                            "prefs.language.follow_system",
                            params: ["lang": localeStore.detectedSystemEndonym]
                        )
                    )
                    .tag("system")

                    Divider()

                    ForEach(languageChoices) { entry in
                        Text(entry.endonym)
                            .tag(entry.code)
                    }
                }
                .pickerStyle(.menu)
            }

            Section {
                DisclosureGroup(localeStore.ui("settings.advanced"), isExpanded: advancedBinding) {
                    LabeledContent {
                        Button(localeStore.ui(viewModel.isHealing ? "settings.healing" : "settings.heal_btn")) {
                            Task { await viewModel.runSelfHeal() }
                        }
                        .buttonStyle(.bordered)
                        .disabled(viewModel.isHealing)
                    } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(localeStore.ui("settings.heal_btn"))
                            if let report = viewModel.lastHealReport {
                                Text(healSummary(report))
                                    .font(.caption)
                                    .foregroundStyle(report.state.isVerifiedHealthy ? .green : .orange)
                            }
                        }
                    }

                    LabeledContent(localeStore.ui("settings.local_proxy")) {
                        Text(viewModel.status?.mixedListen ?? "—")
                            .font(.body.monospaced())
                            .foregroundStyle(.secondary)
                            .ltrTechnicalField()
                    }

                    LabeledContent(localeStore.ui("settings.sysproxy_state")) {
                        Text(
                            localeStore.ui(
                                viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"
                            )
                        )
                        .foregroundStyle(viewModel.isSysProxyEnabled ? .green : .secondary)
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Text(localeStore.ui("settings.ai_section"))
                            Spacer()
                            if viewModel.totalActiveAiGovernanceCount > 0 {
                                Button(localeStore.ui("ai.takeover")) {
                                    Task { await viewModel.preemptAiLeases() }
                                }
                                .buttonStyle(.bordered)
                                .controlSize(.small)
                            }
                        }

                        if viewModel.auditEntries.isEmpty {
                            Text(localeStore.ui("settings.audit_empty"))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        } else {
                            ForEach(viewModel.auditEntries.suffix(5).reversed()) { entry in
                                HStack {
                                    Text(entry.stage)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(.secondary)
                                        .ltrTechnicalField()
                                    Spacer()
                                    Text(entry.reason)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                        .lineLimit(1)
                                }
                            }
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(localeStore.ui("settings.title"))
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

    private func healSummary(_ report: HealReport) -> String {
        if report.state.isVerifiedHealthy {
            return localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
        }
        return localeStore.ui("settings.heal_fail")
    }
}
