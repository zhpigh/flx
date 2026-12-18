// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 0 (`Home`): Executive overview with Hero control card, Top 4 quick-switch nodes,
/// 3-state routing mode card with plain-language status, and Live Connections + Mesh summary strip.
struct HomeOverviewView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var hoveredTileId: String?

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var currentMode: RoutingMode { viewModel.status?.mode ?? .rule }

    var body: AnyView {
        var items: [AnyView] = [
            AnyView(HomeHeroControlCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        ]
        if viewModel.status?.pendingTx != nil { items.append(alertStrip) }
        if viewModel.totalActiveAiGovernanceCount > 0 { items.append(aiActiveNoticeStrip) }
        items.append(quickNodesCard)
        items.append(routingModeCard)
        items.append(liveAndMeshSummaryCard)
        if let fb = activeInlineFeedback { items.append(inlineFeedbackRow(fb)) }

        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 14, items)
                .flxPad(.top, 36).flxPad(.horizontal, 26).flxPad(.bottom, 24)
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

    // MARK: - Banners

    private var alertStrip: AnyView {
        flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("tx.banner"), 12.5, .medium, palette.textPrimary),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("tx.cancel"), height: 28, horizontalPadding: 12, palette: palette) {
                flxTask { await viewModel.rollbackPendingTransaction() }
            },
            CraftPrimaryButton(title: localeStore.ui("tx.confirm"), height: 28, horizontalPadding: 12, fontSize: 12, palette: palette) {
                flxTask { await viewModel.confirmPendingTransaction() }
            }
        ]).flxPad(.horizontal, 14).flxFrame(height: 38).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private var aiActiveNoticeStrip: AnyView {
        let count = viewModel.totalActiveAiGovernanceCount
        let isHovered = hoveredTileId == "__ai_notice"
        return _flxPlainBtn(
            flxHList(spacing: 8, [
                flxIcon("sparkles", 12, .medium, palette.textSecondary),
                CraftStatusDot(color: palette.statusAmber, size: 5.5),
                flxText(localeStore.ui("home.pill_ai_active", params: ["count": "\(count)"]), 12, .medium, palette.textPrimary),
                flxSpacer(),
                flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary)
            ])
            .flxPad(.horizontal, 14).flxFrame(height: 36)
            .craftBoxSurface(fill: isHovered ? palette.rowHoverFill : palette.cardSurface, border: palette.cardBorder, radius: 10, lineWidth: 0.5)
        ) {
            viewModel.openSettings(section: .aiModels)
        }.flxHover { setHover("__ai_notice", $0) }
    }

    // MARK: - Card 1: Quick-Switch Top Nodes

    private var quickNodesCard: AnyView {
        let p = palette
        let quickNodes = viewModel.homeQuickSwitchNodes
        let isAuto = viewModel.isAutoSelectOutbound
        let isAllHovered = hoveredTileId == "__all_nodes"
        let isAutoHovered = hoveredTileId == "__auto_select"

        var headerItems: [AnyView] = [
            flxIcon("bolt.fill", 11.5, .medium, p.textSecondary),
            flxText(localeStore.ui("home.quick_nodes_title"), 13, .semibold, p.textPrimary),
            flxSpacer(8)
        ]
        if !quickNodes.isEmpty {
            headerItems.append(_flxPlainBtn(
                flxHList(spacing: 4, [
                    flxText(localeStore.ui("nodes.auto_select_title"), 11, isAuto ? .semibold : .medium, isAuto ? p.sidebarSelectedText : (isAutoHovered ? p.textPrimary : p.textSecondary))
                ])
                .flxPad(.horizontal, 10).flxFrame(height: 24)
                .craftBoxSurface(
                    fill: isAuto ? p.tileSelectedFill : (isAutoHovered ? p.rowHoverFill : (p.isDark ? p.cardSurface : p.cardSecondary)),
                    border: isAuto ? p.tileSelectedBorder : (isAutoHovered ? (p.isDark ? Color.white.opacity(0.09) : p.cardBorder) : .clear),
                    radius: 6,
                    lineWidth: 0.5
                )
            ) {
                if !isAuto { flxTask { _ = await viewModel.selectAutoFastest() } }
            }.flxA11yLabel(localeStore.ui("nodes.auto_select_title")).flxHover { setHover("__auto_select", $0) })
        }
        headerItems.append(_flxPlainBtn(
            flxHList(spacing: 4, [
                flxText(localeStore.ui("home.quick_nodes_all"), 11.5, .medium, isAllHovered ? p.textPrimary : p.textSecondary),
                flxIcon("chevron.right", 9, .semibold, p.textTertiary)
            ])
            .flxPad(.horizontal, 7).flxFrame(height: 24)
            .craftBg(isAllHovered ? p.rowHoverFill : .clear, radius: 6)
        ) {
            viewModel.selectPage(.connect)
        }.flxHover { setHover("__all_nodes", $0) })

        let bodyContent: AnyView
        if quickNodes.isEmpty {
            bodyContent = flxHList(alignment: .center, spacing: 12, [
                flxIcon("globe", 14, .regular, p.textTertiary),
                flxText(localeStore.ui("home.quick_nodes_empty_hint"), 12, .regular, p.textSecondary)
                    .flxLineLimit(2).flxFixed(horizontal: false, vertical: true),
                flxSpacer(8),
                CraftPrimaryButton(
                    title: localeStore.ui("home.exit_import_cta"),
                    systemImage: "plus",
                    height: 30,
                    horizontalPadding: 12,
                    fontSize: 12,
                    palette: p
                ) {
                    viewModel.lastAddError = nil
                    viewModel.isAddSheetPresented = true
                }
            ]).flxPad(.vertical, 6)
        } else {
            var rows: [AnyView] = []
            var idx = 0
            while idx < quickNodes.count {
                let left = quickNodeTile(quickNodes[idx])
                let right: AnyView = (idx + 1 < quickNodes.count)
                    ? quickNodeTile(quickNodes[idx + 1])
                    : AnyView(Color.clear).flxFlexFrame(maxWidth: .infinity).flxFrame(height: 44)
                rows.append(flxHList(spacing: 8, [left, right]))
                idx += 2
            }
            bodyContent = flxVList(spacing: 8, rows)
        }

        if quickNodes.isEmpty {
            return flxVList(alignment: .leading, spacing: 10, [
                flxHList(alignment: .center, spacing: 7, headerItems),
                bodyContent
            ]).flxPad(flxEdge(18, 16)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
        }
        return flxVList(alignment: .leading, spacing: 10, [
            flxHList(alignment: .center, spacing: 7, headerItems).flxPad(.horizontal, 2),
            bodyContent
        ]).flxPad(.vertical, 2)
    }

    @inline(never)
    private func quickNodeTile(_ node: OutboundNode) -> AnyView {
        let p = palette
        let tileId = "node:\(node.name)"
        let isSelected = isQuickNodeSelected(node)
        let isHovered = hoveredTileId == tileId
        let lat = viewModel.latencyDisplay(for: node)
        let label = viewModel.humanizedNodeLabel(node)
        let fgPrimary = isSelected ? p.sidebarSelectedText : p.textPrimary
        let latText = quickLatencyLabel(for: lat)
        let latColor: Color = {
            if lat == .untested { return isSelected ? p.textSecondary : p.textTertiary }
            return craftLatencyColor(for: lat, palette: p)
        }()
        let leadIcon: AnyView = isSelected
            ? flxIcon("checkmark", 10.5, .bold, p.sidebarSelectedText).flxFrame(width: 14, alignment: .center)
            : SignalStrengthBars(display: lat, palette: p, compact: true).flxFrame(width: 14, alignment: .center)

        let tileFill: Color = isSelected
            ? p.tileSelectedFill
            : (isHovered ? (p.isDark ? Color(hex: 0x1D1D1D) : p.rowHoverFill) : (p.isDark ? Color(hex: 0x151515) : p.cardSecondary))
        let tileBorder: Color = isSelected
            ? p.tileSelectedBorder
            : (isHovered ? (p.isDark ? Color.white.opacity(0.09) : p.cardBorder) : .clear)

        return _flxPlainBtn(
            flxHList(alignment: .center, spacing: 8, [
                leadIcon,
                flxText(label, 12.5, isSelected ? .semibold : .medium, fgPrimary)
                    .flxLineLimit(1, trunc: .tail),
                flxSpacer(4),
                flxText(latText, 11.5, .regular, latColor, .monospaced)
                    .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField()
            ])
            .flxPad(.horizontal, 14).flxFrame(height: 46)
            .flxFlexFrame(maxWidth: .infinity)
            .craftBoxSurface(
                fill: tileFill,
                border: tileBorder,
                radius: 10,
                lineWidth: 0.5
            )
            .flxShapeRR(10)
        ) {
            flxTask { await viewModel.selectNode(node.name) }
        }.flxA11yLabel(label).flxHover { setHover(tileId, $0) }
    }

    private func isQuickNodeSelected(_ node: OutboundNode) -> Bool {
        if viewModel.isAutoSelectOutbound {
            return viewModel.autoSelectFastestNode?.name == node.name
        }
        return viewModel.status?.selectedOutbound == node.name
    }

    private func quickLatencyLabel(for display: NodeLatencyDisplay) -> String {
        switch display {
        case .measured(let ms): return "\(ms) ms"
        case .timeout: return localeStore.ui("nodes.timeout")
        case .untested: return viewModel.connectionPhase == .connected ? localeStore.ui("home.exit_ready") : "—"
        }
    }

    // MARK: - Card 2: Routing Mode & Plain-Language Explanation

    private var routingModeCard: AnyView {
        let p = palette
        let modes = RoutingMode.allCases
        let selectedIdx = modes.firstIndex(of: currentMode) ?? 0
        let enabledRules = viewModel.userRules.filter(\.enabled).count
        let isRulesHovered = hoveredTileId == "__rules_link"

        var topItems: [AnyView] = [
            flxIcon("arrow.triangle.branch", 12, .medium, p.textSecondary),
            flxText(localeStore.ui("home.mode_card_title"), 13, .semibold, p.textPrimary)
        ]
        if enabledRules == 0 {
            topItems.append(_flxPlainBtn(
                flxHList(spacing: 4, [
                    flxIcon("sparkles", 10, .medium, isRulesHovered ? p.textPrimary : p.textSecondary),
                    flxText(localeStore.ui("home.rules_zero_cta"), 11, .medium, isRulesHovered ? p.textPrimary : p.textSecondary)
                ])
                .flxPad(.horizontal, 10).flxFrame(height: 24)
                .craftBg(isRulesHovered ? p.rowHoverFill : p.cardSecondary, radius: 6).flxShapeRR(6)
            ) {
                flxTask { _ = await viewModel.applyRecommendedSplitRules() }
            }.flxDisabled(viewModel.wave3031.isApplyingRecommendedRules)
             .flxA11yLabel(localeStore.ui("home.rules_zero_cta"))
             .flxHover { setHover("__rules_link", $0) })
        } else {
            topItems.append(_flxPlainBtn(
                flxHList(spacing: 4, [
                    flxText(localeStore.ui("home.pill_rules", params: ["count": "\(enabledRules)"]), 11, .medium, isRulesHovered ? p.textPrimary : p.textSecondary).flxMonospacedDigit(),
                    flxIcon("chevron.right", 8.5, .semibold, p.textTertiary)
                ])
                .flxPad(.horizontal, 10).flxFrame(height: 24)
                .craftBg(isRulesHovered ? p.rowHoverFill : p.cardSecondary, radius: 6).flxShapeRR(6)
            ) {
                viewModel.selectPage(.rules)
            }.flxA11yLabel(localeStore.ui("nav.rules")).flxHover { setHover("__rules_link", $0) })
        }
        topItems.append(flxSpacer(8))
        topItems.append(flxSegmented(
            labels: modes.map { localeStore.ui("home.mode.\($0.rawValue)") },
            selected: selectedIdx,
            helps: modes.map { localeStore.ui("help.mode_global.\($0.rawValue)") },
            palette: p
        ) { idx in
            flxTask { await viewModel.setMode(modes[idx]) }
        })

        return flxVList(alignment: .leading, spacing: 10, [
            flxHList(alignment: .center, spacing: 8, topItems),
            flxText(localeStore.ui("home.mode_desc.\(currentMode.rawValue)"), 12, .regular, p.textSecondary)
                .flxLineLimit(2).flxFixed(horizontal: false, vertical: true)
        ]).flxPad(flxEdge(18, 16)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
    }

    // MARK: - Card 3: Live Connections & Mesh Summary Strip

    private var liveAndMeshSummaryCard: AnyView {
        let p = palette
        let stats = viewModel.liveConnState.stats
        let activeConns = max(
            stats?.activeCount ?? viewModel.liveConnState.activeCount,
            max(Int(viewModel.trafficStats.activeConnections), viewModel.recentConnections.filter(\.active).count)
        )
        let statsUp = stats?.totalUploadBytes ?? 0
        let statsDown = stats?.totalDownloadBytes ?? 0
        let totalUp = (statsUp + statsDown) > 0 ? statsUp : viewModel.trafficStats.totalUpBytes
        let totalDown = (statsUp + statsDown) > 0 ? statsDown : viewModel.trafficStats.totalDownBytes
        let onlinePeers = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
        let isConnHovered = hoveredTileId == "__live_conn"
        let isMeshHovered = hoveredTileId == "__mesh_summary"

        let connSegment = _flxPlainBtn(
            flxVList(alignment: .leading, spacing: 4, [
                flxHList(spacing: 6, [
                    flxIcon("arrow.left.arrow.right", 11.5, .medium, p.textSecondary),
                    flxText(localeStore.ui("liveconn.open_entry"), 12.5, .semibold, p.textPrimary).flxLineLimit(1),
                    flxText(localeStore.ui("home.summary_active_conns", params: ["count": "\(activeConns)"]), 11, .medium, p.textSecondary, .monospaced).flxLineLimit(1),
                    flxSpacer(4),
                    flxIcon("chevron.right", 9, .semibold, p.textTertiary)
                ]),
                flxText("↑ \(TrafficFormatter.formatBytes(totalUp)) · ↓ \(TrafficFormatter.formatBytes(totalDown))", 11.5, .regular, p.textSecondary, .monospaced)
                    .flxLineLimit(1).ltrTechnicalField()
            ])
            .flxPad(flxEdge(14, 12))
            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            .craftBg(isConnHovered ? p.rowHoverFill : .clear, radius: 10)
            .flxShapeRR(10)
        ) {
            viewModel.openLiveConnectionsSheet()
        }.flxHover { setHover("__live_conn", $0) }

        var meshTop: [AnyView] = [
            flxIcon("laptopcomputer.and.iphone", 11.5, .medium, p.textSecondary),
            flxText(localeStore.ui("home.summary_mesh_title"), 12.5, .semibold, p.textPrimary).flxLineLimit(1)
        ]
        if onlinePeers > 0 { meshTop.append(CraftStatusDot(color: p.statusGreen, size: 5.5)) }
        meshTop.append(flxSpacer(4))
        meshTop.append(flxIcon("chevron.right", 9, .semibold, p.textTertiary))

        let meshSub = onlinePeers > 0
            ? localeStore.ui("home.summary_mesh_online", params: ["count": "\(onlinePeers)"])
            : localeStore.ui("home.mesh_zero_cta")

        let meshSegment = _flxPlainBtn(
            flxVList(alignment: .leading, spacing: 4, [
                flxHList(spacing: 6, meshTop),
                flxText(meshSub, 11.5, onlinePeers > 0 ? .regular : .medium, p.textSecondary)
                    .flxMonospacedDigit().flxLineLimit(1)
            ])
            .flxPad(flxEdge(14, 12))
            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            .craftBg(isMeshHovered ? p.rowHoverFill : .clear, radius: 8)
            .flxShapeRR(8)
        ) {
            if onlinePeers > 0 {
                viewModel.selectPage(.devices)
            } else {
                viewModel.openQuickPairSheet(joinMode: false)
            }
        }.flxA11yLabel(onlinePeers > 0 ? localeStore.ui("home.summary_mesh_title") : localeStore.ui("home.mesh_zero_cta"))
         .flxHover { setHover("__mesh_summary", $0) }

        let roamAction = CraftBorderedButton(
            title: localeStore.ui(viewModel.liveConnState.isRoaming ? "liveconn.action_roaming" : "liveconn.action_roam"),
            systemImage: "arrow.clockwise",
            height: 28,
            horizontalPadding: 12,
            palette: p,
            disabled: viewModel.liveConnState.isRoaming || viewModel.connectionPhase == .offline
        ) {
            flxTask { _ = await viewModel.triggerManualRoam() }
        }.flxPad(.horizontal, 14)

        return flxHList(alignment: .center, spacing: 0, [
            connSegment,
            Rectangle().fill(p.hairline).flxFrame(width: 0.5, height: 34),
            meshSegment,
            Rectangle().fill(p.hairline).flxFrame(width: 0.5, height: 34),
            roamAction
        ]).flxPad(.vertical, 2).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
    }

    private func inlineFeedbackRow(_ fb: (text: String, isError: Bool)) -> AnyView {
        flxHList(spacing: 6, [
            CraftStatusDot(color: fb.isError ? palette.statusRed : palette.statusGreen, size: 5.5),
            flxText(fb.text, 11.5, .medium, fb.isError ? palette.statusRed : palette.textPrimary).flxLineLimit(1),
            flxSpacer()
        ]).flxPad(.horizontal, 12).flxFrame(height: 28).craftBoxSurface(fill: palette.cardSecondary, border: palette.hairline, radius: 8, lineWidth: 0.5)
    }

    private var activeInlineFeedback: (text: String, isError: Bool)? {
        if let msg = viewModel.liveConnState.statusBanner, !msg.isEmpty { return (msg, viewModel.liveConnState.isStatusBannerError) }
        if let msg = viewModel.ruleFeedbackMessage, !msg.isEmpty { return (msg, viewModel.isRuleFeedbackError) }
        if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty { return (msg, viewModel.isNetworkRecoverError) }
        return nil
    }

    private func setHover(_ id: String, _ hovering: Bool) {
        hoveredTileId = hovering ? id : (hoveredTileId == id ? nil : hoveredTileId)
    }
}
