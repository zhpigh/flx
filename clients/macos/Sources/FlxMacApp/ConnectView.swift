// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Shadowrocket-grade compact Home page:
/// - Top connection bar (status dot + current node + live ↑/↓ speed + master toggle)
/// - Single action bar (Smart/Global/Direct mode + Test Speed + Add)
/// - Grouped compact node list with colored real TCP latency (`NodeListSectionView`)
/// - Silent AI co-governance (0 px normally; 1 gentle bottom strip only when AI leases exist)
struct ConnectView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(spacing: 12) {
            topConnectionCard
            actionBar

            NodeListSectionView(
                viewModel: viewModel,
                localeStore: localeStore,
                palette: palette
            )

            if viewModel.status?.pendingTx != nil {
                pendingTxStrip
            } else if viewModel.totalActiveAiGovernanceCount > 0 {
                aiCoGovernanceStrip
            }
        }
        .padding(.horizontal, 20)
        .padding(.top, 18)
        .padding(.bottom, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    }

    // MARK: - Top Connection Control Bar

    private var topConnectionCard: some View {
        HStack(spacing: 14) {
            Circle()
                .fill(connectionDotColor)
                .frame(width: 10, height: 10)

            VStack(alignment: .leading, spacing: 3) {
                Text(currentNodeHeadline)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)

                HStack(spacing: 12) {
                    Text("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))")
                    Text("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))")
                }
                .font(.system(size: 12, weight: .regular, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .ltrTechnicalField()
            }

            Spacer(minLength: 8)

            MacSwitchToggle(
                isOn: viewModel.isSysProxyEnabled,
                palette: palette,
                isDisabled: viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline
            ) { next in
                Task { await viewModel.setMasterSwitch(next) }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 13)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    // MARK: - Single Action Bar

    private var actionBar: some View {
        let selectedSegmentBg = palette.colorScheme == .dark
            ? palette.bgRaised.swiftUIColor
            : palette.bgElevated.swiftUIColor

        return HStack(spacing: 10) {
            HStack(spacing: 2) {
                let currentMode = viewModel.status?.mode ?? .rule
                ForEach(RoutingMode.allCases) { mode in
                    let isSelected = mode == currentMode
                    Button {
                        Task { await viewModel.setMode(mode) }
                    } label: {
                        Text(localeStore.ui("mode.\(mode.rawValue)"))
                            .font(.system(size: 12.5, weight: isSelected ? .semibold : .regular))
                            .foregroundStyle(
                                isSelected
                                    ? palette.textPrimary.swiftUIColor
                                    : palette.textSecondary.swiftUIColor
                            )
                            .padding(.horizontal, 14)
                            .frame(height: 28)
                            .background(
                                RoundedRectangle(cornerRadius: 7)
                                    .fill(isSelected ? selectedSegmentBg : .clear)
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
                RoundedRectangle(cornerRadius: 9)
                    .fill(palette.bgSubtle.swiftUIColor)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 9)
                    .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
            )

            Spacer(minLength: 8)

            Button {
                Task { await viewModel.testLatency() }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "speedometer")
                        .font(.system(size: 12.5, weight: .medium))
                    Text(localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"))
                        .font(.system(size: 12.5, weight: .medium))
                }
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .padding(.horizontal, 12)
                .frame(height: 32)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 8)
                        .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
                )
            }
            .buttonStyle(.plain)
            .disabled(viewModel.userNodes.isEmpty || viewModel.isTestingLatency)
            .opacity(viewModel.userNodes.isEmpty ? 0.5 : 1.0)

            Button {
                viewModel.lastAddError = nil
                viewModel.lastSubFetchResult = nil
                viewModel.lastImportResult = nil
                viewModel.isAddSheetPresented = true
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "plus")
                        .font(.system(size: 12, weight: .semibold))
                    Text(localeStore.ui("action.add"))
                        .font(.system(size: 12.5, weight: .semibold))
                }
                .foregroundStyle(palette.accentContrast.swiftUIColor)
                .padding(.horizontal, 13)
                .frame(height: 32)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.accent.swiftUIColor)
                )
            }
            .buttonStyle(.plain)
        }
    }

    // MARK: - Silent AI Co-Governance & Pending Tx Strips (0 px when inactive)

    private var aiCoGovernanceStrip: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(palette.statusAmber.swiftUIColor)
                .frame(width: 7, height: 7)
            Text(localeStore.ui("ai.banner"))
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
            Spacer()
            Button(localeStore.ui("ai.takeover")) {
                Task { await viewModel.preemptAiLeases() }
            }
            .buttonStyle(.plain)
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(palette.statusAmber.swiftUIColor)
            .padding(.horizontal, 10)
            .padding(.vertical, 4)
            .background(
                RoundedRectangle(cornerRadius: 6)
                    .fill(palette.statusAmberSubtle.swiftUIColor)
            )
        }
        .padding(.horizontal, 14)
        .frame(height: 38)
        .background(
            RoundedRectangle(cornerRadius: 9)
                .fill(palette.statusAmberSubtle.swiftUIColor.opacity(0.65))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 9)
                .strokeBorder(palette.statusAmber.swiftUIColor.opacity(0.28), lineWidth: 1)
        )
    }

    private var pendingTxStrip: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(palette.accent.swiftUIColor)
                .frame(width: 7, height: 7)
            Text(localeStore.ui("tx.banner"))
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
            Spacer()
            Button(localeStore.ui("tx.cancel")) {
                Task { await viewModel.rollbackPendingTransaction() }
            }
            .buttonStyle(.plain)
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(palette.textSecondary.swiftUIColor)
            Button(localeStore.ui("tx.confirm")) {
                Task { await viewModel.confirmPendingTransaction() }
            }
            .buttonStyle(.plain)
            .font(.system(size: 12, weight: .semibold))
            .foregroundStyle(palette.accent.swiftUIColor)
        }
        .padding(.horizontal, 14)
        .frame(height: 38)
        .background(
            RoundedRectangle(cornerRadius: 9)
                .fill(palette.accentSubtle.swiftUIColor)
        )
    }

    // MARK: - Helpers

    private var currentNodeHeadline: String {
        guard viewModel.isSysProxyEnabled,
              let selected = viewModel.status?.selectedOutbound,
              !selected.isEmpty else {
            return localeStore.ui("status.disconnected")
        }
        if selected.lowercased() == "direct" {
            return localeStore.ui("mode.direct")
        }
        return selected
    }

    private var connectionDotColor: Color {
        switch viewModel.connectionPhase {
        case .connected:
            return viewModel.isSysProxyEnabled
                ? palette.statusSuccess.swiftUIColor
                : palette.textMuted.swiftUIColor.opacity(0.55)
        case .connecting, .reconnecting:
            return palette.statusAmber.swiftUIColor
        case .offline:
            return palette.statusDanger.swiftUIColor
        }
    }
}
