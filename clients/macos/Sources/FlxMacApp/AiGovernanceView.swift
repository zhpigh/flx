// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 3 (`AI`): Dedicated Human & AI Co-Governance workbench.
@MainActor @inline(never)
func AiGovernanceView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let activeLeaseCount = max(viewModel.status?.activeLeases ?? 0, viewModel.leases.count)
    let isolatedCount = max(viewModel.status?.activeIsolatedProxies ?? 0, viewModel.isolatedProxies.count)
    let mcp: (label: String, dot: Color) = {
        switch viewModel.connectionPhase {
        case .connected: return (localeStore.ui(_Uk.ai_mcp_ready), palette.statusGreen)
        case .connecting, .reconnecting: return (localeStore.ui(_Uk.status_reconnecting), palette.statusAmber)
        case .offline: return (localeStore.ui(_Uk.status_disconnected), palette.statusRed)
        }
    }()
    func metricColumn(label: String, value: String, dotColor: Color?) -> AnyView {
        var valRow: [AnyView] = []
        if let dotColor { valRow.append(CraftStatusDot(color: dotColor)) }
        valRow.append(palette.m(value, _fs(30, 2, 21, 1)))
        return flxV2(4, palette.t(label, _fs(23, 0, 22)), flxHL(6, valRow)).flxFillWLead().flxPadH(10)
    }
    let vSep = AnyView(Rectangle().fill(palette.hairline)).flxFrame(width: 0.5, height: 34)
    let statusBody: AnyView
    if viewModel.leases.isEmpty && viewModel.isolatedProxies.isEmpty {
        statusBody = flxH3(8, CraftStatusDot(color: mcp.dot), palette.t(viewModel.connectionPhase == .connected ? localeStore.ui(_Uk.ai_idle_summary) : localeStore.ui(_Uk.status_offline), _fs(25, 0, 22)), flxSpacer())
    } else {
        var rows: [AnyView] = []
        for lease in viewModel.leases {
            rows.append(flxH4(10, palette.dot(29), flxV2(2, palette.t(lease.reason.isEmpty ? lease.rule.id : lease.reason, _fs(25, 1, 21, 1)), palette.t("\(viewModel.displayActorLabel(lease.actorId)) · \(viewModel.displayOutboundName(lease.rule.outbound))", _fs(22, 0, 22, 1))), flxSpacer(8), palette.m("\(viewModel.remainingSeconds(until: lease.expiresAtMs))s", _fs(23, 0, 29, 4))))
        }
        if !viewModel.leases.isEmpty && !viewModel.isolatedProxies.isEmpty { rows.append(palette.div()) }
        for proxy in viewModel.isolatedProxies {
            rows.append(flxH4(10, palette.dot(29), flxV2(2, palette.t(proxy.reason.isEmpty ? proxy.listenAddr : proxy.reason, _fs(25, 1, 21, 1)), palette.m("\(viewModel.displayActorLabel(proxy.actorId)) · \(proxy.listenAddr) · \(viewModel.displayOutboundName(proxy.outbound))", _fs(22, 0, 22, 5))), flxSpacer(8), palette.m("\(viewModel.remainingSeconds(until: proxy.expiresAtMs))s", _fs(23, 0, 29, 4))))
        }
        statusBody = flxVC(10, rows)
    }
    let card1 = flxV3(14, flxH5(0, metricColumn(label: localeStore.ui(_Uk.ai_mcp_status), value: mcp.label, dotColor: mcp.dot), vSep, metricColumn(label: localeStore.ui(_Uk.ai_active_leases), value: "\(activeLeaseCount)", dotColor: activeLeaseCount > 0 ? palette.statusAmber : nil), vSep, metricColumn(label: localeStore.ui(_Uk.ai_isolated_proxies), value: "\(isolatedCount)", dotColor: isolatedCount > 0 ? palette.statusAmber : nil)), palette.div(), statusBody).flxCard(palette, 16, 16)

    var auditRows: [AnyView] = [palette.u(localeStore, _Uk.ai_audit_title, _fs(26, 2, 21))]
    if viewModel.auditEntries.isEmpty {
        auditRows.append(palette.u(localeStore, _Uk.settings_audit_empty, _fs(25, 0, 22)).flxPad(.vertical, 8))
    } else {
        var list: [AnyView] = []
        for (idx, entry) in viewModel.auditEntries.suffix(8).reversed().enumerated() {
            if idx > 0 { list.append(palette.div()) }
            let low = _flxLow(entry.actorId)
            let isAi = low.contains("ai") || low.contains("mcp")
            list.append(flxH4(10, CraftStatusDot(color: isAi ? palette.statusAmber : palette.accent), palette.t(entry.reason, _fs(25, 0, 21, 1)), flxSpacer(8), CraftProtocolBadge(label: viewModel.displayActorLabel(entry.actorId), palette: palette)).flxPad(.vertical, 9))
        }
        auditRows.append(flxVC(0, list))
    }
    let card2 = flxVL(10, auditRows).flxCard(palette, 16, 16)

    return _flxIntState(1) { st in
        let isDrawerOpen = (st.wrappedValue & 1) != 0
        let isBtnHover = (st.wrappedValue & 2) != 0
        var hdrItems: [AnyView] = [palette.u(localeStore, _Uk.ai_title, _fs(40, 2, 21)).flxTrack(-0.35), flxSpacer()]
        if !isDrawerOpen {
            hdrItems.append(_flxPlainBtn(
                flxIcon("sidebar.right", 13, .regular, isBtnHover ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 26, height: 26).craftBg(isBtnHover ? palette.rowHoverFill : .clear, radius: 6)
            ) { withAnimation(.easeInOut(duration: 0.16)) { _flxSetBit(st, 1, true) } }
                .flxHelp(localeStore.ui(_Uk.inspector_toggle_help)).flxHover { _flxSetBit(st, 2, $0) })
        }
        let mainStage = flxScroll(.vertical, indicators: false, flxV3(14, flxHL(8, hdrItems), card1, card2).flxPad(24)).flxClip()
        return flxGeo { size in
            let drawerWidth: CGFloat = size.width < 680 ? 236 : 268
            var cols: [AnyView] = [mainStage.flxFill().flxFillBg(palette.stage)]
            if isDrawerOpen {
                cols.append(palette.div().flxFrame(width: 0.5).flxFlexFrame(maxHeight: .infinity))
                cols.append(AiSafetyInspectorDrawer(
                    palette: palette, localeStore: localeStore,
                    onToggleClose: { withAnimation(.easeInOut(duration: 0.16)) { _flxSetBit(st, 1, false) } },
                    onEmergencyTakeover: { flxTask { await viewModel.preemptAiLeases() } }
                ).flxFrame(width: drawerWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(palette.listColumn))
            }
            return flxHL(0, cols)
        }
    }
}
