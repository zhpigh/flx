// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Card 1 of `HomeOverviewView`: sole visual focus for connection status, master switch,
/// current default exit + latency, and connected-only live throughput.
@MainActor @inline(never)
func HomeHeroControlCard(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = palette
    let isConnected = viewModel.isProtectedActive
    let activeNode = viewModel.effectiveDefaultExitNode
    let dotColor = craftConnectionDotColor(
        phase: viewModel.connectionPhase,
        isSysProxyEnabled: viewModel.isSysProxyEnabled,
        palette: p
    )
    let headline = isConnected ? localeStore.ui(_Uk.status_connected)
        : (viewModel.connectionPhase == .offline ? localeStore.ui(_Uk.status_offline)
            : (viewModel.connectionPhase == .connected ? localeStore.ui(_Uk.status_disconnected) : localeStore.ui(_Uk.status_reconnecting)))

    var topRow: [AnyView] = [
        CraftStatusDot(color: dotColor, size: 7.5),
        p.t(headline, _fs(42, 2, 21)).flxTrack(-0.35).flxLineLimit(1)
    ]
    if viewModel.isModeOverriddenByNode {
        topRow.append(CraftProtocolBadge(label: localeStore.ui(_Uk.inspector_override_active_pill), palette: p))
    }
    topRow.append(flxSpacer(8))
    topRow.append(CraftToggleSwitch(
        isOn: viewModel.isSysProxyEnabled,
        activeColor: p.accent,
        palette: p,
        disabled: viewModel.isTogglingSysProxy,
        accessibilityLabel: localeStore.ui(_Uk.help_master_switch)
    ) {
        viewModel.requestHeroMasterSwitchFromUI($0)
    }.flxHelp(localeStore.ui(_Uk.help_master_switch)))

    let bottomSection: AnyView
    if isConnected {
        let hasLive = TrafficFormatter.hasLiveSparklineSignal(samples: viewModel.trafficHistory, isActive: isConnected)
        var trafficRows: [AnyView] = [
            flxHList(alignment: .firstTextBaseline, spacing: 12, [
                p.n("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))", _fs(36, 2, 21))
                    .flxTrack(-0.3).flxLineLimit(1).flxNoWrap().ltrTechnicalField(),
                p.n("↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", _fs(24, 1, 22))
                    .flxLineLimit(1).flxNoWrap().ltrTechnicalField(),
                flxSpacer(6),
                p.n("↓ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalDownBytes)) · ↑ \(TrafficFormatter.formatBytes(viewModel.trafficStats.totalUpBytes))", _fs(23, 0, 22))
                .flxLineLimit(1).ltrTechnicalField()
            ])
        ]
        if hasLive {
            trafficRows.append(
                AnyView(SpeedSparklineView(samples: viewModel.trafficHistory, isActive: isConnected, palette: p).flxFrame(height: 30).transition(.opacity))
            )
        }
        bottomSection = AnyView(flxVL(8, trafficRows).animation(.easeInOut(duration: 0.18), value: hasLive))
    } else {
        bottomSection = p.u(localeStore, "home.disconnected_ready_hint", _fs(25, 0, 22)).flxLineLimit(1)
    }

    let hintBar: AnyView? = viewModel.masterSwitchInlineHint.map {
        _heroInlineHintBar($0, viewModel: viewModel, localeStore: localeStore, palette: p)
    } ?? (viewModel.allRoutableNodesTimedOut && !viewModel.isTestingLatency
        ? _heroAllTimedOutBar(viewModel: viewModel, localeStore: localeStore, palette: p)
        : nil)

    return _flxIntState(0) { st in
        let isExitHovered = (st.wrappedValue & 1) != 0
        let isConcurrentExpanded = (st.wrappedValue & 2) != 0
        var exitRowItems: [AnyView] = [
            _heroDefaultExitControl(activeNode: activeNode, isExitHovered: isExitHovered, viewModel: viewModel, palette: p, localeStore: localeStore) { _flxSetBit(st, 1, $0) },
            flxSpacer(8)
        ]
        if !viewModel.routableUserNodes.isEmpty {
            exitRowItems.append(p.bt(localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"), viewModel.isTestingLatency ? "hourglass" : "speedometer", _bf(28, 12, 24, false, viewModel.isTestingLatency || viewModel.connectionPhase == .offline)) { await viewModel.testLatency() }.flxHelp(localeStore.ui(_Uk.help_speed_test)))
        }
        var cardItems: [AnyView] = [flxHL(8, topRow)]
        if let hintBar { cardItems.append(hintBar) }
        cardItems.append(flxHL(8, exitRowItems))
        cardItems.append(
            Wave31NodeGroupViews.homeConcurrentCapsule(
                viewModel: viewModel, palette: p, localeStore: localeStore, isExpanded: isConcurrentExpanded
            ) {
                withAnimation(.easeInOut(duration: 0.15)) { _flxSetBit(st, 2, !isConcurrentExpanded) }
            }
        )
        cardItems.append(p.div())
        cardItems.append(bottomSection)
        return flxVL(14, cardItems).flxPad(20, 18).flxClip().flxCard(p)
    }
}

@MainActor @inline(never)
private func _heroInlineHintBar(_ hint: MasterSwitchInlineHint, viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette p: FlxCraftPalette) -> AnyView {
    flxH5(8, p.ic(hint == .missingNodes ? "globe" : "shield", _fs(24, 1, 29)), p.u(localeStore, hint.messageKey, _fs(24, 1, 21)).flxLineLimit(2).flxWrap(), flxSpacer(6), p.pb(localeStore.ui(hint.actionKey), nil, _bf(28, 12, 24, false, false)) { viewModel.performMasterSwitchInlineHintAction() }, _flxPlainBtn(p.ic("xmark", _fs(20, 1, 23)).flxFrame(width: 22, height: 22)) { viewModel.dismissMasterSwitchInlineHint() }.flxA11yLabel(localeStore.ui(_Uk.add_cancel))).flxPad(12, 8).flxBg(p, 4, 8)
}

@MainActor @inline(never)
private func _heroAllTimedOutBar(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette p: FlxCraftPalette) -> AnyView {
    flxH5(8, p.ic("bolt.slash", _fs(23, 1, 22)), p.u(localeStore, _Uk.nodes_all_timeout_hint, _fs(24, 0, 22)).flxLineLimit(2).flxWrap(), flxSpacer(6), p.ubt(localeStore, _Uk.nodes_retest_cta, "speedometer", _bf(26, 10, 24, false, viewModel.isTestingLatency || viewModel.connectionPhase == .offline)) { await viewModel.testLatency() }, p.upb(localeStore, _Uk.home_switch_hint_import_cta, nil, _bf(26, 10, 23, false, false)) {
            viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
        }).flxPad(12, 8).flxBox(p, 4, 6, 8)
}

@MainActor @inline(never)
private func _heroDefaultExitControl(
    activeNode: OutboundNode?, isExitHovered: Bool, viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore, onHover: @escaping (Bool) -> Void
) -> AnyView {
    if viewModel.routableUserNodes.isEmpty {
        return palette.upb(localeStore, _Uk.home_exit_import_cta, "plus", _bf(28, 12, 24, false, false)) {
            viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
        }
    }
    let exitLabel = viewModel.homeExitDisplayName()
    var items: [AnyView] = [
        palette.ic("globe", _fs(24, 0, 22)),
        palette.t(exitLabel, _fs(26, 1, 21)).flxLineLimit(1, trunc: .tail)
    ]
    if let activeNode, !activeNode.isBuiltin {
        items.append(palette.t("·", _fs(24, 0, 23)))
        if viewModel.isTestingLatency {
            items.append(palette.u(localeStore, _Uk.action_testing, _fs(24, 1, 22)).flxLineLimit(1).flxNoWrap())
        } else {
            let base = viewModel.latencyDisplay(for: activeNode)
            let lat: NodeLatencyDisplay = (base == .untested && (viewModel.status?.lastRttMs ?? 0) > 0) ? .measured(viewModel.status?.lastRttMs ?? 0) : base
            items.append(flxNumericText(latencyText(for: lat, localeStore: localeStore), 12, .medium, craftLatencyColor(for: lat, palette: palette)).flxLineLimit(1).flxNoWrap().ltrTechnicalField())
        }
    }
    items.append(palette.ic("chevron.right", _fs(19, 2, 23)))
    return AnyView(_flxPlainBtn(
        flxHL(6, items).flxPadH(10).flxFrame(height: 30)
            .craftBg(isExitHovered ? palette.rowHoverFill : palette.cardSecondary, radius: 8)
            .flxShapeRR(8)
    ) { viewModel.selectPage(.connect) }
    .flxA11yLabel(exitLabel)
    .flxHelp(localeStore.ui(_Uk.home_switch_node_help))
    .flxHover(onHover)
    .animation(.easeInOut(duration: 0.16), value: exitLabel))
}
