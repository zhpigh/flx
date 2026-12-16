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

    private var alertStripsIfNeeded: AnyView {
        guard viewModel.status?.pendingTx != nil else { return AnyView(EmptyView()) }
        return AnyView(HStack(spacing: 8) {
            CraftStatusDot(color: palette.statusAmber, size: 6)
            flxText(localeStore.ui("tx.banner"), 12.5, .medium, palette.textPrimary)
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
        .craftElevatedCard(palette: palette, cornerRadius: 10))
    }

    // MARK: - Tier 2: Ultra-Light Clickable Summary Pills (AI pill appears dynamically only when active)

    private var summaryPillsRow: AnyView {
        let enabledRulesCount = viewModel.userRules.filter(\.enabled).count
        let onlinePeersCount = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
        let aiCount = viewModel.totalActiveAiGovernanceCount

        return AnyView(HStack(spacing: 8) {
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

            if aiCount > 0 {
                summaryPill(
                    id: "ai",
                    symbol: "sparkles",
                    title: localeStore.ui("home.pill_ai_active", params: ["count": "\(aiCount)"]),
                    dotColor: palette.statusAmber
                ) {
                    viewModel.selectPage(.ai)
                }
            }

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 2))
    }

    private func summaryPill(
        id: String,
        symbol: String,
        title: String,
        dotColor: Color?,
        action: @escaping () -> Void
    ) -> AnyView {
        let isHovered = hoveredPill == id
        return AnyView(Button(action: action) {
            HStack(spacing: 6) {
                flxIcon(symbol, 11.5, .regular, isHovered ? palette.textPrimary : palette.textSecondary)

                if let dotColor {
                    CraftStatusDot(color: dotColor, size: 5.5)
                }

                flxText(title, 12, .medium, palette.textPrimary)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)

                flxIcon("chevron.right", 9, .semibold, palette.textTertiary)
            }
            .padding(.horizontal, 14)
            .frame(height: 32)
            .craftCapsuleSurface(fill: isHovered ? palette.rowHoverFill : palette.cardSurface, border: palette.cardBorder, lineWidth: 0.5)
            .padding(.horizontal, 2)
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            hoveredPill = hovering ? id : (hoveredPill == id ? nil : hoveredPill)
        })
    }

    // MARK: - Tier 3: Clean Live Connections Main Card

    private var liveConnectionsCard: AnyView {
        AnyView(VStack(spacing: 0) {
            HStack(spacing: 8) {
                flxIcon("arrow.left.arrow.right", 11.5, .medium, palette.textSecondary)

                flxText(localeStore.ui("connect.tab_connections"), 13, .semibold, palette.textPrimary)

                flxText("\(viewModel.recentConnections.count)", 11, .regular, palette.textTertiary, .monospaced)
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
                    flxIcon("arrow.clockwise", 11.5, .regular, isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 24, height: 24)
                        .craftBg(isRefreshHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .buttonStyle(.plain)
                .onHover { isRefreshHovered = $0 }
            }
            .padding(.horizontal, 16)
            .frame(height: 44)

            flxDivider(palette.hairline)

            VStack(alignment: .leading, spacing: 8) {
                if let feedback = activeInlineFeedback {
                    HStack(spacing: 6) {
                        CraftStatusDot(color: feedback.isError ? palette.statusRed : palette.statusGreen, size: 5.5)
                        flxText(feedback.text, 11.5, .medium, feedback.isError ? palette.statusRed : palette.textPrimary)
                            .lineLimit(1)
                        Spacer()
                    }
                    .padding(.horizontal, 10)
                    .frame(height: 26)
                    .craftBg(palette.inputFill, radius: 7)
                }

                if viewModel.recentConnections.isEmpty {
                    HStack(spacing: 8) {
                        flxIcon("arrow.left.arrow.right", 12, .regular, palette.textTertiary)
                        flxText(localeStore.ui("connect.connections_empty"), 12.5, .regular, palette.textSecondary)
                        Spacer()
                    }
                    .padding(.vertical, 14)
                } else {
                    VStack(spacing: 0) {
                        ForEach(Array(viewModel.recentConnections.prefix(6).enumerated()), id: \.element.id) { idx, conn in
                            if idx > 0 {
                                flxDivider(palette.hairline)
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
            .padding(flxEdge(14, 10))
        }
        .clipped()
        .craftElevatedCard(palette: palette, cornerRadius: 12))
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
