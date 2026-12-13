// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Docked 360pt right inspector (never a canvas-blocking overlay drawer; toggled via `Cmd+\`).
/// Hosts: Nodes switcher, Single-URL route diagnostics waterfall, live Audit log,
/// and Preferences (tri-state theme + anti-lost searchable Language Popover).
struct DockedInspectorView: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxThemePalette
    @State private var showLanguagePopover: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            tabBar
            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)

            ScrollView {
                Group {
                    switch viewModel.activeInspectorTab {
                    case .nodes:
                        nodesContent
                    case .diagnose:
                        diagnoseContent
                    case .audit:
                        auditContent
                    case .preferences:
                        preferencesContent
                    }
                }
                .padding(20)
            }
        }
        .frame(width: 360)
        .frame(maxHeight: .infinity)
        .background(palette.bgSidebar.swiftUIColor)
        .overlay(alignment: .leading) {
            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(width: 1)
        }
    }

    private var tabBar: some View {
        HStack(spacing: 4) {
            ForEach(InspectorTab.allCases) { tab in
                let isSelected = viewModel.activeInspectorTab == tab
                Button {
                    viewModel.activeInspectorTab = tab
                } label: {
                    Text(viewModel.localeStore.ui("inspector.\(tab.rawValue)"))
                        .font(.system(size: 12, weight: isSelected ? .semibold : .regular))
                        .foregroundStyle(
                            isSelected
                                ? palette.textPrimary.swiftUIColor
                                : palette.textSecondary.swiftUIColor
                        )
                        .padding(.horizontal, 10)
                        .frame(height: 28)
                        .background(
                            RoundedRectangle(cornerRadius: 6)
                                .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
                        )
                }
                .buttonStyle(.plain)
            }
            Spacer()
        }
        .padding(.horizontal, 14)
        .padding(.top, 14)
        .padding(.bottom, 10)
    }

    // MARK: - Nodes Tab

    private var nodesContent: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(viewModel.nodes) { node in
                let isSelected = viewModel.status?.selectedOutbound == node.name
                Button {
                    Task { await viewModel.selectNode(node.name) }
                } label: {
                    HStack(spacing: 10) {
                        Text(AppViewModel.isoCode(for: node.name))
                            .font(.system(size: 11, weight: .semibold, design: .monospaced))
                            .foregroundStyle(
                                isSelected
                                    ? palette.accent.swiftUIColor
                                    : palette.textSecondary.swiftUIColor
                            )
                            .frame(width: 30, height: 22)
                            .background(
                                RoundedRectangle(cornerRadius: 5)
                                    .fill(isSelected ? palette.accentSubtle.swiftUIColor : palette.bgSubtle.swiftUIColor)
                            )
                            .ltrTechnicalField()

                        VStack(alignment: .leading, spacing: 2) {
                            Text(node.name)
                                .font(.system(size: 13, weight: isSelected ? .medium : .regular))
                                .foregroundStyle(palette.textPrimary.swiftUIColor)
                                .lineLimit(1)
                            if !node.server.isEmpty {
                                Text("\(node.server):\(node.port)")
                                    .font(.system(size: 11, design: .monospaced))
                                    .foregroundStyle(palette.textMuted.swiftUIColor)
                                    .lineLimit(1)
                                    .ltrTechnicalField()
                            }
                        }

                        Spacer()

                        Text(node.protocolName.uppercased())
                            .font(.system(size: 10, weight: .medium, design: .monospaced))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 3)
                            .background(
                                RoundedRectangle(cornerRadius: 4)
                                    .fill(palette.bgSubtle.swiftUIColor)
                            )
                            .ltrTechnicalField()
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 9)
                    .background(
                        RoundedRectangle(cornerRadius: 8)
                            .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    // MARK: - Single-URL Route Diagnostics Tab

    private var diagnoseContent: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                TextField(
                    viewModel.localeStore.ui("diagnose.placeholder"),
                    text: $viewModel.diagnoseUrlInput
                )
                .textFieldStyle(.plain)
                .font(.system(size: 13, design: .monospaced))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .padding(.horizontal, 10)
                .frame(height: 34)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
                .ltrTechnicalField()
                .onSubmit {
                    Task { await viewModel.runDiagnose() }
                }

                Button {
                    Task { await viewModel.runDiagnose() }
                } label: {
                    Text(viewModel.localeStore.ui(viewModel.isDiagnosing ? "diagnose.running" : "diagnose.run"))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.accentContrast.swiftUIColor)
                        .padding(.horizontal, 12)
                        .frame(height: 34)
                        .background(
                            RoundedRectangle(cornerRadius: 8)
                                .fill(palette.accent.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .disabled(viewModel.isDiagnosing)
            }

            if let report = viewModel.lastDiagnoseReport {
                diagnoseReportView(report)
            } else {
                Text(viewModel.localeStore.ui("diagnose.empty"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .lineSpacing(3)
            }
        }
    }

    private func diagnoseReportView(_ report: DiagnoseReport) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Circle()
                    .fill(report.probeOk ? palette.statusSuccess.swiftUIColor : palette.statusDanger.swiftUIColor)
                    .frame(width: 8, height: 8)
                Text("\(report.host):\(report.port)")
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .ltrTechnicalField()
                Spacer()
                if let ms = report.latencyMs {
                    Text("\(ms) ms")
                        .font(.system(size: 12, weight: .medium, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.statusSuccess.swiftUIColor)
                        .ltrTechnicalField()
                }
            }

            if let fakeIp = report.fakeIp {
                HStack(spacing: 6) {
                    Text("Fake-IP")
                        .font(.system(size: 11))
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                    Text(fakeIp)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .ltrTechnicalField()
                }
            }

            // Step-by-step waterfall (DNS -> Rule -> Outbound -> TCP probe)
            VStack(alignment: .leading, spacing: 0) {
                ForEach(report.steps) { step in
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: step.ok ? "checkmark.circle" : "xmark.circle")
                            .font(.system(size: 13, weight: .regular))
                            .foregroundStyle(
                                step.ok
                                    ? palette.statusSuccess.swiftUIColor
                                    : palette.statusDanger.swiftUIColor
                            )
                            .padding(.top, 1)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(step.stepId)
                                .font(.system(size: 11, weight: .medium, design: .monospaced))
                                .foregroundStyle(palette.textMuted.swiftUIColor)
                                .ltrTechnicalField()
                            Text(step.detail.localized)
                                .font(.system(size: 12))
                                .foregroundStyle(palette.textPrimary.swiftUIColor)
                        }
                    }
                    .padding(.vertical, 8)
                    Rectangle()
                        .fill(palette.borderHairline.swiftUIColor)
                        .frame(height: 1)
                }
            }

            Text(report.advice.localized)
                .font(.system(size: 12))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
        }
    }

    // MARK: - Live Audit Log Tab

    private var auditContent: some View {
        VStack(alignment: .leading, spacing: 0) {
            if viewModel.auditEntries.isEmpty {
                Text(viewModel.localeStore.ui("audit.empty"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
            } else {
                ForEach(viewModel.auditEntries.reversed()) { entry in
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text("v\(entry.stateVersion)")
                                .font(.system(size: 11, weight: .medium, design: .monospaced))
                                .monospacedDigit()
                                .foregroundStyle(palette.accent.swiftUIColor)
                                .ltrTechnicalField()
                            Text(entry.stage)
                                .font(.system(size: 11, weight: .medium, design: .monospaced))
                                .foregroundStyle(palette.textPrimary.swiftUIColor)
                                .ltrTechnicalField()
                            Spacer()
                            Text(entry.actorId)
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(palette.textMuted.swiftUIColor)
                                .ltrTechnicalField()
                        }
                        Text(viewModel.localeStore.translate(key: entry.messageKey, params: entry.params))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                    }
                    .padding(.vertical, 10)
                    Rectangle()
                        .fill(palette.borderHairline.swiftUIColor)
                        .frame(height: 1)
                }
            }
        }
    }

    // MARK: - Preferences Tab (Zero Save Buttons)

    private var preferencesContent: some View {
        VStack(alignment: .leading, spacing: 20) {
            // Tri-state Theme: System / Light / Dark
            VStack(alignment: .leading, spacing: 8) {
                Text(viewModel.localeStore.ui("prefs.theme"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)

                HStack(spacing: 2) {
                    ForEach(ThemePreference.allCases) { pref in
                        let isSelected = viewModel.themeController.preference == pref
                        Button {
                            Task { await viewModel.setThemePreference(pref) }
                        } label: {
                            Text(viewModel.localeStore.ui("prefs.theme.\(pref.rawValue)"))
                                .font(.system(size: 12, weight: isSelected ? .medium : .regular))
                                .foregroundStyle(
                                    isSelected
                                        ? palette.textPrimary.swiftUIColor
                                        : palette.textSecondary.swiftUIColor
                                )
                                .frame(maxWidth: .infinity)
                                .frame(height: 30)
                                .background(
                                    RoundedRectangle(cornerRadius: 7)
                                        .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(3)
                .background(
                    RoundedRectangle(cornerRadius: 9)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
            }

            // Anti-lost Searchable Global Language Popover trigger
            VStack(alignment: .leading, spacing: 8) {
                Text(viewModel.localeStore.ui("prefs.language"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)

                Button {
                    showLanguagePopover.toggle()
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "globe")
                            .font(.system(size: 14, weight: .regular))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Text(activeLanguageButtonLabel)
                            .font(.system(size: 13))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .lineLimit(1)
                        Spacer()
                        Image(systemName: "chevron.up.chevron.down")
                            .font(.system(size: 11, weight: .regular))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 8)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                }
                .buttonStyle(.plain)
                .popover(isPresented: $showLanguagePopover, arrowEdge: .bottom) {
                    LanguagePopoverView(
                        viewModel: viewModel,
                        palette: palette,
                        isPresented: $showLanguagePopover
                    )
                }
            }

            Text(viewModel.localeStore.ui("prefs.autosave_hint"))
                .font(.system(size: 11))
                .foregroundStyle(palette.textMuted.swiftUIColor)
        }
    }

    private var activeLanguageButtonLabel: String {
        if viewModel.localeStore.preference.lowercased() == "system" {
            return viewModel.localeStore.ui(
                "prefs.language.follow_system",
                params: ["lang": viewModel.localeStore.detectedSystemEndonym]
            )
        }
        return viewModel.localeStore.entry(for: viewModel.localeStore.preference)?.endonym
            ?? viewModel.localeStore.preference
    }
}
