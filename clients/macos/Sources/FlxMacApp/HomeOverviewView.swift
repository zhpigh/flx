// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 0 (`Home`): Minimalist 3-tier executive overview (strictly zero 2x2 dashboard tiles):
/// - Tier 1: `HomeHeroControlCard` (global status, master switch, clickable Default Exit -> Nodes,
///   global Rule|Global|Direct switch, live up/down speed + honest sparkline)
/// - Tier 2: Single row of 3 lightweight clickable summary pills (`Rules` / `Mesh` / `AI`)
/// - Tier 3: Clean Live Connections main card (1-click `Set Rule` per row + quick `Test All` & `Repair`)
struct HomeOverviewView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var hoveredPill: String?
    @State private var hoveredConnId: String?
    @State private var isRefreshHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 14) {
                HomeHeroControlCard(
                    viewModel: viewModel,
                    palette: palette,
                    localeStore: localeStore
                )

                alertStripsIfNeeded
                summaryPillsRow
                liveConnectionsCard
            }
            .padding(.top, 38)
            .padding(.horizontal, 24)
            .padding(.bottom, 24)
        }
        .clipped()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette.stage)
        .onAppear {
            guard viewModel.connectionPhase == .connected else { return }
            if viewModel.isSysProxyEnabled {
                Task { await viewModel.fetchConnections() }
            }
            if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty {
                Task { await viewModel.refreshRules() }
            }
            if viewModel.meshPeers.isEmpty && viewModel.liquidStatus == nil {
                Task { await viewModel.fetchDevicesCollections() }
            }
        }
    }

    @ViewBuilder
    private var alertStripsIfNeeded: some View {
        if let message = viewModel.bannerMessage, !message.isEmpty {
            HStack(spacing: 8) {
                CraftStatusDot(color: viewModel.isBannerError ? palette.statusRed : palette.statusAmber, size: 6)
                Text(message)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)
                Spacer(minLength: 6)
                Button {
                    viewModel.bannerMessage = nil
                    viewModel.isBannerError = false
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(palette.textTertiary)
                        .frame(width: 20, height: 20)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 14)
            .frame(height: 36)
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        }

        if viewModel.status?.pendingTx != nil {
            HStack(spacing: 8) {
                CraftStatusDot(color: palette.accent, size: 6)
                Text(localeStore.ui("tx.banner"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                Spacer()
                CraftBorderedButton(title: localeStore.ui("tx.cancel"), height: 26, horizontalPadding: 10, palette: palette) {
                    Task { await viewModel.rollbackPendingTransaction() }
                }
                CraftPrimaryButton(title: localeStore.ui("tx.confirm"), height: 26, horizontalPadding: 10, fontSize: 12, palette: palette) {
                    Task { await viewModel.confirmPendingTransaction() }
                }
            }
            .padding(.horizontal, 14)
            .frame(height: 38)
            .craftElevatedCard(palette: palette, cornerRadius: 10)
        }
    }

    // MARK: - Tier 2: 3 Ultra-Light Clickable Summary Pills

    private var summaryPillsRow: some View {
        let enabledRulesCount = viewModel.userRules.filter(\.enabled).count
        let onlinePeersCount = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
        let aiCount = viewModel.totalActiveAiGovernanceCount
        let aiTitle: String
        let aiDot: Color
        if viewModel.connectionPhase == .offline {
            aiTitle = localeStore.ui("home.pill_ai_offline")
            aiDot = palette.statusRed
        } else if aiCount > 0 {
            aiTitle = localeStore.ui("home.pill_ai_active", params: ["count": "\(aiCount)"])
            aiDot = palette.statusAmber
        } else {
            aiTitle = localeStore.ui("home.pill_ai_ready")
            aiDot = palette.statusGreen
        }

        return HStack(spacing: 8) {
            summaryPill(
                id: "rules",
                symbol: "line.3.horizontal.decrease.circle",
                title: localeStore.ui("home.pill_rules", params: ["count": "\(enabledRulesCount)"]),
                dotColor: enabledRulesCount > 0 ? palette.accent : nil
            ) {
                viewModel.selectPage(.rules)
            }

            summaryPill(
                id: "mesh",
                symbol: "laptopcomputer.and.iphone",
                title: localeStore.ui("home.pill_mesh", params: ["count": "\(onlinePeersCount)"]),
                dotColor: onlinePeersCount > 0 ? palette.statusGreen : nil
            ) {
                viewModel.selectPage(.devices)
            }

            summaryPill(
                id: "ai",
                symbol: "sparkles",
                title: aiTitle,
                dotColor: aiDot
            ) {
                viewModel.selectPage(.ai)
            }

            Spacer(minLength: 0)
        }
    }

    private func summaryPill(
        id: String,
        symbol: String,
        title: String,
        dotColor: Color?,
        action: @escaping () -> Void
    ) -> some View {
        let isHovered = hoveredPill == id
        return Button(action: action) {
            HStack(spacing: 6) {
                Image(systemName: symbol)
                    .font(.system(size: 11.5, weight: .regular))
                    .foregroundStyle(isHovered ? palette.textPrimary : palette.textSecondary)

                if let dotColor {
                    CraftStatusDot(color: dotColor, size: 5.5)
                }

                Text(title)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)

                Image(systemName: "chevron.right")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(palette.textTertiary)
            }
            .padding(.horizontal, 12)
            .frame(height: 32)
            .background(
                isHovered ? palette.rowHoverFill : palette.cardSurface,
                in: Capsule()
            )
            .overlay {
                Capsule()
                    .strokeBorder(palette.cardBorder, lineWidth: 0.5)
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            hoveredPill = hovering ? id : (hoveredPill == id ? nil : hoveredPill)
        }
    }

    // MARK: - Tier 3: Clean Live Connections Main Card

    private var liveConnectionsCard: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "arrow.left.arrow.right")
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(palette.textSecondary)

                Text(localeStore.ui("connect.tab_connections"))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)

                Text("\(viewModel.recentConnections.count)")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(palette.textTertiary)
                    .ltrTechnicalField()

                Spacer(minLength: 8)

                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
                    systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
                    height: 26,
                    horizontalPadding: 9,
                    palette: palette,
                    disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
                ) {
                    Task { await viewModel.testLatency() }
                }

                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isRecoveringNetwork ? "recover.running" : "connect.tab_heal"),
                    systemImage: "stethoscope",
                    height: 26,
                    horizontalPadding: 9,
                    palette: palette,
                    disabled: viewModel.isRecoveringNetwork
                ) {
                    Task { await viewModel.recoverNetwork(reason: .manual) }
                }

                Button {
                    Task { await viewModel.fetchConnections() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.system(size: 11.5))
                        .foregroundStyle(isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 24, height: 24)
                        .background(
                            isRefreshHovered ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .onHover { isRefreshHovered = $0 }
            }
            .padding(.horizontal, 16)
            .frame(height: 44)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            VStack(alignment: .leading, spacing: 8) {
                if let feedback = activeInlineFeedback {
                    HStack(spacing: 6) {
                        CraftStatusDot(color: feedback.isError ? palette.statusRed : palette.statusGreen, size: 5.5)
                        Text(feedback.text)
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(feedback.isError ? palette.statusRed : palette.textPrimary)
                            .lineLimit(1)
                        Spacer()
                    }
                    .padding(.horizontal, 10)
                    .frame(height: 26)
                    .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                }

                if viewModel.recentConnections.isEmpty {
                    HStack(spacing: 8) {
                        Image(systemName: "arrow.left.arrow.right")
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textTertiary)
                        Text(localeStore.ui("connect.connections_empty"))
                            .font(.system(size: 12.5))
                            .foregroundStyle(palette.textSecondary)
                        Spacer()
                    }
                    .padding(.vertical, 14)
                } else {
                    VStack(spacing: 0) {
                        ForEach(Array(viewModel.recentConnections.prefix(6).enumerated()), id: \.element.id) { idx, conn in
                            if idx > 0 {
                                Rectangle()
                                    .fill(palette.hairline)
                                    .frame(height: 0.5)
                            }
                            LiveConnectionRow(
                                conn: conn,
                                isHovered: hoveredConnId == conn.id,
                                palette: palette,
                                localeStore: localeStore,
                                onHoverChanged: { hovering in
                                    hoveredConnId = hovering ? conn.id : (hoveredConnId == conn.id ? nil : hoveredConnId)
                                },
                                onQuickRule: { target, outbound in
                                    Task { await viewModel.createQuickDomainRule(fromTarget: target, outbound: outbound) }
                                }
                            )
                        }
                    }
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
        }
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var activeInlineFeedback: (text: String, isError: Bool)? {
        if let msg = viewModel.ruleFeedbackMessage, !msg.isEmpty {
            return (msg, viewModel.isRuleFeedbackError)
        }
        if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty {
            return (msg, viewModel.isNetworkRecoverError)
        }
        return nil
    }
}
