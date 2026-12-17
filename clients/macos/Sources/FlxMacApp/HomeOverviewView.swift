// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 0 (`Home`): Minimalist 3-tier executive overview.
struct HomeOverviewView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var hoveredPill: String?
    @State private var hoveredConnId: String?
    @State private var isRefreshHovered: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        var items: [AnyView] = [AnyView(HomeHeroControlCard(viewModel: viewModel, palette: palette, localeStore: localeStore))]
        if viewModel.status?.pendingTx != nil { items.append(alertStrip) }
        items.append(summaryPillsRow)
        items.append(liveConnectionsCard)

        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 14, items).flxPad(.top, 38).flxPad(.horizontal, 24).flxPad(.bottom, 24)
        )
        .flxClip().flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)
        .flxOnAppear {
            guard viewModel.connectionPhase == .connected else { return }
            if viewModel.isSysProxyEnabled { flxTask { await viewModel.fetchConnections() } }
            if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty { flxTask { await viewModel.refreshRules() } }
            if viewModel.meshPeers.isEmpty && viewModel.liquidStatus == nil { flxTask { await viewModel.fetchDevicesCollections() } }
            flxTask { await viewModel.fetchActiveExits() }
        }
    }

    private var alertStrip: AnyView {
        flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("tx.banner"), 12.5, .medium, palette.textPrimary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("tx.cancel"), height: 26, horizontalPadding: 10, palette: palette) {
                flxTask { await viewModel.rollbackPendingTransaction() }
            },
            CraftPrimaryButton(title: localeStore.ui("tx.confirm"), height: 26, horizontalPadding: 10, fontSize: 12, palette: palette) {
                flxTask { await viewModel.confirmPendingTransaction() }
            }
        ]).flxPad(.horizontal, 14).flxFrame(height: 38).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private var summaryPillsRow: AnyView {
        let enabledRules = viewModel.userRules.filter(\.enabled).count
        let onlinePeers = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
        let aiCount = viewModel.totalActiveAiGovernanceCount
        var pills: [AnyView] = [
            summaryPill(id: "rules", symbol: "line.3.horizontal.decrease.circle", title: localeStore.ui("home.pill_rules", params: ["count": "\(enabledRules)"]), dotColor: enabledRules > 0 ? palette.accent : nil) { viewModel.selectPage(.rules) },
            summaryPill(id: "mesh", symbol: "laptopcomputer.and.iphone", title: localeStore.ui("home.pill_mesh", params: ["count": "\(onlinePeers)"]), dotColor: onlinePeers > 0 ? palette.statusGreen : nil) { viewModel.selectPage(.devices) }
        ]
        if aiCount > 0 {
            pills.append(summaryPill(id: "ai", symbol: "sparkles", title: localeStore.ui("home.pill_ai_active", params: ["count": "\(aiCount)"]), dotColor: palette.statusAmber) { viewModel.selectPage(.ai) })
        }
        pills.append(flxSpacer(0))
        return flxHList(spacing: 8, pills).flxPad(.horizontal, 2)
    }

    private func summaryPill(id: String, symbol: String, title: String, dotColor: Color?, action: @escaping () -> Void) -> AnyView {
        let isHovered = hoveredPill == id
        var items: [AnyView] = [flxIcon(symbol, 11.5, .regular, isHovered ? palette.textPrimary : palette.textSecondary)]
        if let dotColor { items.append(CraftStatusDot(color: dotColor, size: 5.5)) }
        items.append(flxText(title, 12, .medium, palette.textPrimary).flxLineLimit(1).flxFixed(horizontal: true, vertical: false))
        items.append(flxIcon("chevron.right", 9, .semibold, palette.textTertiary))
        return _flxPlainBtn(
            flxHList(spacing: 6, items)
                .flxPad(.horizontal, 14).flxFrame(height: 32)
                .craftCapsuleSurface(fill: isHovered ? palette.rowHoverFill : palette.cardSurface, border: palette.cardBorder, lineWidth: 0.5)
                .flxPad(.horizontal, 2).contentShape(Capsule()).flxAny(),
            action: action
        ).flxHover { hovering in hoveredPill = hovering ? id : (hoveredPill == id ? nil : hoveredPill) }
    }

    private var liveConnectionsCard: AnyView {
        let header = flxHList(spacing: 8, [
            flxIcon("arrow.left.arrow.right", 11.5, .medium, palette.textSecondary),
            flxText(localeStore.ui("connect.tab_connections"), 13, .semibold, palette.textPrimary),
            flxText("\(viewModel.recentConnections.count)", 11, .regular, palette.textTertiary, .monospaced).ltrTechnicalField(),
            flxSpacer(8),
            CraftBorderedButton(
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.test_all_speed"),
                systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
                height: 26, horizontalPadding: 9, palette: palette,
                disabled: viewModel.userNodes.isEmpty || viewModel.isTestingLatency
            ) { flxTask { await viewModel.testLatency() } },
            CraftBorderedButton(
                title: localeStore.ui(viewModel.isRecoveringNetwork ? "recover.running" : "connect.tab_heal"),
                systemImage: "stethoscope", height: 26, horizontalPadding: 9, palette: palette,
                disabled: viewModel.isRecoveringNetwork
            ) { flxTask { await viewModel.recoverNetwork(reason: .manual) } },
            _flxPlainBtn(
                flxIcon("arrow.clockwise", 11.5, .regular, isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 24, height: 24).craftBg(isRefreshHovered ? palette.rowHoverFill : .clear, radius: 6)
            ) { flxTask { await viewModel.fetchConnections() } }.flxHover { isRefreshHovered = $0 }
        ]).flxPad(.horizontal, 16).flxFrame(height: 44)

        var bodyRows: [AnyView] = []
        if let fb = activeInlineFeedback {
            bodyRows.append(flxHList(spacing: 6, [
                CraftStatusDot(color: fb.isError ? palette.statusRed : palette.statusGreen, size: 5.5),
                flxText(fb.text, 11.5, .medium, fb.isError ? palette.statusRed : palette.textPrimary).flxLineLimit(1),
                flxSpacer()
            ]).flxPad(.horizontal, 10).flxFrame(height: 26).craftBg(palette.inputFill, radius: 7))
        }
        if viewModel.recentConnections.isEmpty {
            bodyRows.append(flxHList(spacing: 8, [
                flxIcon("arrow.left.arrow.right", 12, .regular, palette.textTertiary),
                flxText(localeStore.ui("connect.connections_empty"), 12.5, .regular, palette.textSecondary),
                flxSpacer()
            ]).flxPad(.vertical, 14))
        } else {
            var connRows: [AnyView] = []
            for (idx, conn) in viewModel.recentConnections.prefix(6).enumerated() {
                if idx > 0 { connRows.append(flxDivider(palette.hairline)) }
                connRows.append(LiveConnectionRow(
                    conn: conn, isHovered: hoveredConnId == conn.id, palette: palette, localeStore: localeStore,
                    onHoverChanged: { hovering in hoveredConnId = hovering ? conn.id : (hoveredConnId == conn.id ? nil : hoveredConnId) },
                    onQuickRule: { target, outbound in Task { await viewModel.createQuickDomainRule(fromTarget: target, outbound: outbound) } }
                ))
            }
            bodyRows.append(flxVList(spacing: 0, connRows))
        }
        return flxVList(spacing: 0, [
            header, flxDivider(palette.hairline), flxVList(alignment: .leading, spacing: 8, bodyRows).flxPad(flxEdge(14, 10))
        ]).flxClip().craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var activeInlineFeedback: (text: String, isError: Bool)? {
        if let msg = viewModel.ruleFeedbackMessage, !msg.isEmpty { return (msg, viewModel.isRuleFeedbackError) }
        if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty { return (msg, viewModel.isNetworkRecoverError) }
        return nil
    }
}
