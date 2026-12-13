// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 5 One-Click Self-Heal panel (`heal.run`) obeying strict End-State Truth:
/// NEVER shows green unless `report.state == .healthyVerified` (real bidirectional echo verified).
struct HealInspectorSection: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack(spacing: 8) {
                Image(systemName: "wand.and.stars")
                    .font(.system(size: 13, weight: .regular))
                    .foregroundStyle(palette.accent.swiftUIColor)
                Text(localeStore.ui("heal.title"))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                Spacer()
                if let report = viewModel.lastHealReport {
                    truthBadge(for: report.state)
                }
            }

            HStack(spacing: 8) {
                Group {
                    if isStaticSnapshot {
                        Text(viewModel.healTargetInput.isEmpty ? localeStore.ui("heal.placeholder") : viewModel.healTargetInput)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        TextField(
                            localeStore.ui("heal.placeholder"),
                            text: $viewModel.healTargetInput
                        )
                        .textFieldStyle(.plain)
                        .onSubmit {
                            Task { await viewModel.runSelfHeal() }
                        }
                    }
                }
                .font(.system(size: 12, design: .monospaced))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .padding(.horizontal, 10)
                .frame(height: 32)
                .background(
                    RoundedRectangle(cornerRadius: 7)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
                .ltrTechnicalField()

                Button {
                    Task { await viewModel.runSelfHeal() }
                } label: {
                    Text(localeStore.ui(viewModel.isHealing ? "heal.running" : "heal.action"))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.accentContrast.swiftUIColor)
                        .padding(.horizontal, 11)
                        .frame(height: 32)
                        .background(
                            RoundedRectangle(cornerRadius: 7)
                                .fill(palette.accent.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .disabled(viewModel.isHealing)
            }

            if let report = viewModel.lastHealReport {
                healReportBody(report)
            } else {
                Text(localeStore.ui("heal.empty"))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .lineSpacing(2)
            }
        }
    }

    private func healReportBody(_ report: HealReport) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            // Winning verified path summary (strictly factual)
            HStack(spacing: 8) {
                if let winner = report.winningCandidate {
                    Text(winner)
                        .font(.system(size: 12, weight: .medium, design: .monospaced))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .lineLimit(1)
                        .ltrTechnicalField()
                }
                if let tier = report.winningTier {
                    Text(tier.displayLabel)
                        .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(RoundedRectangle(cornerRadius: 4).fill(palette.bgSubtle.swiftUIColor))
                        .ltrTechnicalField()
                }
                Spacer()
                if let rtt = report.verifiedRttMs {
                    Text("\(rtt) ms")
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(
                            report.state.isVerifiedHealthy
                                ? palette.statusSuccess.swiftUIColor
                                : palette.statusAmber.swiftUIColor
                        )
                        .ltrTechnicalField()
                }
            }

            if let portalUrl = report.captivePortalUrl, !portalUrl.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "wifi.exclamationmark")
                        .font(.system(size: 12))
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                    Text(portalUrl)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .lineLimit(1)
                        .ltrTechnicalField()
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .fill(palette.statusAmberSubtle.swiftUIColor)
                )
            }

            // Escalation ladder probe attempts (flat 1px hairline rows)
            if !report.attempts.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(report.attempts) { attempt in
                        HStack(spacing: 8) {
                            Image(systemName: attempt.ok ? "checkmark.circle" : "xmark.circle")
                                .font(.system(size: 12, weight: .regular))
                                .foregroundStyle(
                                    attempt.ok
                                        ? palette.statusSuccess.swiftUIColor
                                        : palette.textMuted.swiftUIColor
                                )
                            Text(attempt.tier.displayLabel)
                                .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                                .foregroundStyle(palette.textSecondary.swiftUIColor)
                                .frame(width: 62, alignment: .leading)
                                .ltrTechnicalField()
                            Text(attempt.candidate)
                                .font(.system(size: 11.5, design: .monospaced))
                                .foregroundStyle(palette.textPrimary.swiftUIColor)
                                .lineLimit(1)
                                .ltrTechnicalField()
                            Spacer(minLength: 4)
                            if let ms = attempt.rttMs, attempt.ok {
                                Text("\(ms) ms")
                                    .font(.system(size: 11, design: .monospaced))
                                    .monospacedDigit()
                                    .foregroundStyle(palette.statusSuccess.swiftUIColor)
                                    .ltrTechnicalField()
                            } else {
                                Text(attempt.rootCause)
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .foregroundStyle(palette.textMuted.swiftUIColor)
                                    .lineLimit(1)
                                    .ltrTechnicalField()
                            }
                        }
                        .padding(.vertical, 4.5)
                        Rectangle()
                            .fill(palette.borderHairline.swiftUIColor)
                            .frame(height: 1)
                    }
                }
            }

            HStack(spacing: 8) {
                if report.killSwitchKeptArmed {
                    HStack(spacing: 4) {
                        Image(systemName: "lock.shield")
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                        Text(localeStore.ui("heal.killswitch_armed"))
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                }
                Spacer()
                if report.verifiedBidirectionalBytes > 0 {
                    Text("\(String(report.verifiedBidirectionalBytes)) B")
                        .font(.system(size: 10.5, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                        .ltrTechnicalField()
                }
            }
        }
    }

    /// Strict End-State Truth badge: green ONLY for `.healthyVerified`.
    private func truthBadge(for state: HealState) -> some View {
        let fg: Color
        let bg: Color
        switch state {
        case .healthyVerified:
            fg = palette.statusSuccess.swiftUIColor
            bg = palette.statusSuccessSubtle.swiftUIColor
        case .captivePortalAuth, .degraded:
            fg = palette.statusAmber.swiftUIColor
            bg = palette.statusAmberSubtle.swiftUIColor
        case .failed:
            fg = palette.statusDanger.swiftUIColor
            bg = palette.statusDangerSubtle.swiftUIColor
        case .pendingVerify, .connecting:
            fg = palette.textSecondary.swiftUIColor
            bg = palette.bgSubtle.swiftUIColor
        }

        return HStack(spacing: 5) {
            Circle()
                .fill(fg)
                .frame(width: 6, height: 6)
            Text(localeStore.ui("heal.state.\(state.rawValue)"))
                .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                .foregroundStyle(fg)
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 3)
        .background(Capsule().fill(bg))
    }
}
