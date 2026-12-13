// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// 3:1 Calm Computing main control stage:
/// - Upper ~75% visual weight: spacious primary focal group (static precision status dot,
///   32pt exit name + ISO capsule, single `monospacedDigit()` quality summary, singular high-contrast
///   primary CTA, and tactile 3-state `Rule / Global / Direct` segmented capsule).
/// - Lower ~25% visual weight: `SecondaryHairlineRows` (flat 1px hairline rows, empty-state subtraction).
struct PrimaryStageView: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            primaryControlStage
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                .padding(.horizontal, 40)
                .padding(.top, 36)
                .padding(.bottom, 28)

            SecondaryHairlineRows(viewModel: viewModel, palette: palette)
                .padding(.horizontal, 40)
                .padding(.bottom, 28)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette.bgCanvas.swiftUIColor)
    }

    private var primaryControlStage: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack(spacing: 8) {
                Circle()
                    .fill(statusDotColor)
                    .frame(width: 8, height: 8)
                Text(statusLabel)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Spacer(minLength: 8)
                if let version = viewModel.status?.stateVersion {
                    Text(viewModel.localeStore.ui("quality.state_ver", params: ["ver": "\(version)"]))
                        .font(.system(size: 12, weight: .regular, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                        .ltrTechnicalField()
                }
            }

            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Text(displayExitName)
                    .font(.system(size: 32, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                    .truncationMode(.tail)

                Text(AppViewModel.isoCode(for: viewModel.status?.selectedOutbound ?? "direct"))
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                    .ltrTechnicalField()
            }

            Text(latencySummaryLine)
                .font(.system(size: 13, weight: .regular))
                .monospacedDigit()
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .ltrTechnicalField()

            HStack(spacing: 16) {
                Button {
                    Task {
                        if viewModel.connectionPhase == .offline {
                            await viewModel.refreshIfChanged(force: true)
                        } else {
                            await viewModel.togglePrimaryPower()
                        }
                    }
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: primaryCtaSymbol)
                            .font(.system(size: 15, weight: .regular))
                        Text(primaryCtaLabel)
                            .font(.system(size: 14, weight: .medium))
                    }
                    .foregroundStyle(palette.accentContrast.swiftUIColor)
                    .padding(.horizontal, 20)
                    .frame(height: 40)
                    .background(
                        RoundedRectangle(cornerRadius: 10)
                            .fill(palette.accent.swiftUIColor)
                    )
                }
                .buttonStyle(.plain)

                modeSegmentedControl
            }
            .padding(.top, 4)

            if let banner = viewModel.bannerMessage, !banner.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: viewModel.isBannerError ? "exclamationmark.triangle" : "info.circle")
                        .font(.system(size: 13, weight: .regular))
                        .foregroundStyle(
                            viewModel.isBannerError
                                ? palette.statusDanger.swiftUIColor
                                : palette.textSecondary.swiftUIColor
                        )
                    Text(banner)
                        .font(.system(size: 12))
                        .foregroundStyle(
                            viewModel.isBannerError
                                ? palette.statusDanger.swiftUIColor
                                : palette.textSecondary.swiftUIColor
                        )
                        .lineLimit(2)
                }
                .padding(.top, 2)
            }
        }
    }

    private var modeSegmentedControl: some View {
        let currentMode = viewModel.status?.mode ?? .rule
        return HStack(spacing: 2) {
            ForEach(RoutingMode.allCases) { mode in
                let isSelected = (mode == currentMode)
                Button {
                    Task {
                        await viewModel.setMode(mode)
                    }
                } label: {
                    Text(viewModel.localeStore.ui("mode.\(mode.rawValue)"))
                        .font(.system(size: 13, weight: isSelected ? .medium : .regular))
                        .foregroundStyle(
                            isSelected
                                ? palette.textPrimary.swiftUIColor
                                : palette.textSecondary.swiftUIColor
                        )
                        .padding(.horizontal, 14)
                        .frame(height: 32)
                        .background(
                            RoundedRectangle(cornerRadius: 7)
                                .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(palette.bgSubtle.swiftUIColor)
        )
        .animation(.easeOut(duration: 0.15), value: currentMode)
    }

    private var statusDotColor: Color {
        switch viewModel.connectionPhase {
        case .connected:
            return viewModel.isProtectedActive
                ? palette.statusSuccess.swiftUIColor
                : palette.textMuted.swiftUIColor
        case .connecting, .reconnecting:
            return palette.statusAmber.swiftUIColor
        case .offline:
            return palette.statusDanger.swiftUIColor
        }
    }

    private var statusLabel: String {
        switch viewModel.connectionPhase {
        case .connected:
            return viewModel.isProtectedActive
                ? viewModel.localeStore.ui("status.connected")
                : viewModel.localeStore.ui("status.direct")
        case .connecting, .reconnecting:
            return viewModel.localeStore.ui("status.reconnecting")
        case .offline:
            return viewModel.localeStore.ui("status.offline")
        }
    }

    private var displayExitName: String {
        viewModel.status?.selectedOutbound ?? "direct"
    }

    private var latencySummaryLine: String {
        let proto = viewModel.activeOutboundNode?.protocolName.uppercased() ?? "DIRECT"
        let endpoint: String
        if let node = viewModel.activeOutboundNode, !node.server.isEmpty {
            endpoint = "\(node.server):\(String(node.port))"
        } else {
            endpoint = "local"
        }
        if let rtt = viewModel.lastDiagnoseReport?.latencyMs {
            return "\(rtt) ms · \(proto) · \(endpoint)"
        }
        return "\(proto) · \(endpoint) · \(viewModel.nodes.count) nodes"
    }

    private var primaryCtaLabel: String {
        if viewModel.connectionPhase == .offline {
            return viewModel.localeStore.ui("cta.retry")
        }
        return viewModel.isProtectedActive
            ? viewModel.localeStore.ui("cta.disconnect")
            : viewModel.localeStore.ui("cta.connect")
    }

    private var primaryCtaSymbol: String {
        if viewModel.connectionPhase == .offline {
            return "arrow.clockwise"
        }
        return viewModel.isProtectedActive ? "power" : "bolt.horizontal"
    }
}
