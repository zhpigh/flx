// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 3 (`AI`): Dedicated Human & AI Co-Governance workbench.
struct AiGovernanceView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isSafetyDrawerPresented: Bool = true
    @State private var isInspectorBtnHovered: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var activeLeaseCount: Int { max(viewModel.status?.activeLeases ?? 0, viewModel.leases.count) }
    private var isolatedCount: Int { max(viewModel.status?.activeIsolatedProxies ?? 0, viewModel.isolatedProxies.count) }

    private var mcpStatusPresentation: (label: String, dot: Color) {
        switch viewModel.connectionPhase {
        case .connected: return (localeStore.ui("ai.mcp_ready"), palette.statusGreen)
        case .connecting, .reconnecting: return (localeStore.ui("status.reconnecting"), palette.statusAmber)
        case .offline: return (localeStore.ui("status.disconnected"), palette.statusRed)
        }
    }

    var body: AnyView {
        AnyView(GeometryReader { geo in
            bodyContent(drawerWidth: geo.size.width < 680 ? 236 : 268)
        })
    }

    private func bodyContent(drawerWidth: CGFloat) -> AnyView {
        var cols: [AnyView] = [mainConsoleStage.flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)]
        if isSafetyDrawerPresented {
            cols.append(flxDivider(palette.hairline).flxFrame(width: 0.5).flxFlexFrame(maxHeight: .infinity))
            cols.append(AnyView(AiSafetyInspectorDrawer(
                palette: palette, localeStore: localeStore,
                onToggleClose: { withAnimation(.easeInOut(duration: 0.16)) { isSafetyDrawerPresented = false } },
                onEmergencyTakeover: { flxTask { await viewModel.preemptAiLeases() } }
            )).flxFrame(width: drawerWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(palette.listColumn))
        }
        return flxHList(spacing: 0, cols)
    }

    private var mainConsoleStage: AnyView {
        let mcp = mcpStatusPresentation
        var hdrItems: [AnyView] = [flxText(localeStore.ui("ai.title"), 20, .semibold, palette.textPrimary).flxTrack(-0.35), flxSpacer()]
        if !isSafetyDrawerPresented { hdrItems.append(inspectorToggleButton) }

        let vSep = AnyView(Rectangle().fill(palette.hairline)).flxFrame(width: 0.5, height: 34)
        let statusBody: AnyView = (viewModel.leases.isEmpty && viewModel.isolatedProxies.isEmpty)
            ? flxHList(spacing: 8, [
                CraftStatusDot(color: mcp.dot, size: 6),
                flxText(viewModel.connectionPhase == .connected ? localeStore.ui("ai.idle_summary") : localeStore.ui("status.offline"), 12.5, .regular, palette.textSecondary),
                flxSpacer()
            ])
            : activeAiResourcesList

        let card1 = flxVList(alignment: .leading, spacing: 14, [
            flxHList(spacing: 0, [
                metricColumn(label: localeStore.ui("ai.mcp_status"), value: mcp.label, dotColor: mcp.dot),
                vSep,
                metricColumn(label: localeStore.ui("ai.active_leases"), value: "\(activeLeaseCount)", dotColor: activeLeaseCount > 0 ? palette.statusAmber : nil),
                vSep,
                metricColumn(label: localeStore.ui("ai.isolated_proxies"), value: "\(isolatedCount)", dotColor: isolatedCount > 0 ? palette.statusAmber : nil)
            ]),
            flxDivider(palette.hairline),
            statusBody
        ]).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)

        var auditRows: [AnyView] = [flxText(localeStore.ui("ai.audit_title"), 13, .semibold, palette.textPrimary)]
        if viewModel.auditEntries.isEmpty {
            auditRows.append(flxText(localeStore.ui("settings.audit_empty"), 12.5, .regular, palette.textSecondary).flxPad(.vertical, 8))
        } else {
            var list: [AnyView] = []
            for (idx, entry) in viewModel.auditEntries.suffix(8).reversed().enumerated() {
                if idx > 0 { list.append(flxDivider(palette.hairline)) }
                let low = entry.actorId.lowercased()
                let isAi = low.contains("ai") || low.contains("mcp")
                list.append(flxHList(spacing: 10, [
                    CraftStatusDot(color: isAi ? palette.statusAmber : palette.accent, size: 6),
                    flxText(entry.reason, 12.5, .regular, palette.textPrimary).flxLineLimit(1),
                    flxSpacer(8),
                    CraftProtocolBadge(label: viewModel.displayActorLabel(entry.actorId), palette: palette)
                ]).flxPad(.vertical, 9))
            }
            auditRows.append(flxVList(spacing: 0, list))
        }
        let card2 = flxVList(alignment: .leading, spacing: 10, auditRows).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)

        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 14, [flxHList(alignment: .center, spacing: 8, hdrItems), card1, card2]).flxPad(24)
        ).flxClip()
    }

    private var activeAiResourcesList: AnyView {
        var rows: [AnyView] = []
        for lease in viewModel.leases {
            rows.append(flxHList(spacing: 10, [
                CraftStatusDot(color: palette.statusAmber, size: 6),
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(lease.reason.isEmpty ? lease.rule.id : lease.reason, 12.5, .medium, palette.textPrimary).flxLineLimit(1),
                    flxText("\(viewModel.displayActorLabel(lease.actorId)) · \(viewModel.displayOutboundName(lease.rule.outbound))", 11, .regular, palette.textSecondary).flxLineLimit(1)
                ]),
                flxSpacer(8),
                flxText("\(viewModel.remainingSeconds(until: lease.expiresAtMs))s", 11.5, .regular, palette.statusAmber, .monospaced).ltrTechnicalField()
            ]))
        }
        if !viewModel.leases.isEmpty && !viewModel.isolatedProxies.isEmpty { rows.append(flxDivider(palette.hairline)) }
        for proxy in viewModel.isolatedProxies {
            rows.append(flxHList(spacing: 10, [
                CraftStatusDot(color: palette.statusAmber, size: 6),
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(proxy.reason.isEmpty ? proxy.listenAddr : proxy.reason, 12.5, .medium, palette.textPrimary).flxLineLimit(1),
                    flxText("\(viewModel.displayActorLabel(proxy.actorId)) · \(proxy.listenAddr) · \(viewModel.displayOutboundName(proxy.outbound))", 11, .regular, palette.textSecondary, .monospaced).flxLineLimit(1).ltrTechnicalField()
                ]),
                flxSpacer(8),
                flxText("\(viewModel.remainingSeconds(until: proxy.expiresAtMs))s", 11.5, .regular, palette.statusAmber, .monospaced).ltrTechnicalField()
            ]))
        }
        return flxVList(spacing: 10, rows)
    }

    private var inspectorToggleButton: AnyView {
        _flxPlainBtn(
            flxIcon("sidebar.right", 13, .regular, isInspectorBtnHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 26, height: 26).craftBg(isInspectorBtnHovered ? palette.rowHoverFill : .clear, radius: 6)
        ) { withAnimation(.easeInOut(duration: 0.16)) { isSafetyDrawerPresented.toggle() } }
            .flxHelp(localeStore.ui("inspector.toggle_help")).flxHover { isInspectorBtnHovered = $0 }
    }

    private func metricColumn(label: String, value: String, dotColor: Color?) -> AnyView {
        var valRow: [AnyView] = []
        if let dotColor { valRow.append(CraftStatusDot(color: dotColor, size: 6)) }
        valRow.append(flxText(value, 15, .semibold, palette.textPrimary, .monospaced).flxLineLimit(1))
        return flxVList(alignment: .leading, spacing: 4, [
            flxText(label, 11.5, .regular, palette.textSecondary),
            flxHList(spacing: 6, valRow)
        ]).flxFlexFrame(maxWidth: .infinity, alignment: .leading).flxPad(.horizontal, 10)
    }
}
