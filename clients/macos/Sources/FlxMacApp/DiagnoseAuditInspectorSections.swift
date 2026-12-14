// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Single-URL route diagnostics waterfall section inside `DockedInspectorView`.
struct DiagnoseInspectorSection: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                TextField(
                    localeStore.ui("diagnose.placeholder"),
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
                    Text(localeStore.ui(viewModel.isDiagnosing ? "diagnose.running" : "diagnose.run"))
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
                Text(localeStore.ui("diagnose.empty"))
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
                Text("\(report.host):\(String(report.port))")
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
}

/// Live immutable audit log section inside `DockedInspectorView`.
struct AuditInspectorSection: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if viewModel.auditEntries.isEmpty {
                Text(localeStore.ui("audit.empty"))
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
                        Text(localeStore.translate(key: entry.messageKey, params: entry.params))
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
}
