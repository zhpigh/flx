// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 0 (`Home`): Minimalist 3-card overview with unified container grammar:
/// 1. Hero Connection Card (status, master switch, current exit + real latency, connected-only speed)
/// 2. Routing Rules Card (`分流规则` + `规则 / 全局 / 直连` + plain-language summary linking to Rules)
/// 3. Mesh Summary Card (`畅联` single-line summary linking to Devices)
@MainActor @inline(never)
func HomeOverviewView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let currentMode = viewModel.status?.mode ?? .rule
    let heroCard = HomeHeroControlCard(viewModel: viewModel, palette: p, localeStore: localeStore)
    let alertStrip: AnyView? = viewModel.status?.pendingTx != nil ? flxH5(8, p.dot(29), p.u(localeStore, _Uk.tx_banner, _fs(25, 1, 21)), flxSpacer(), p.ubt(localeStore, _Uk.tx_cancel) { await viewModel.rollbackPendingTransaction() }, p.upbt(localeStore, _Uk.tx_confirm, nil, _bf(28, 12, 24, false, false)) { await viewModel.confirmPendingTransaction() }).flxPadH(14).flxFrame(height: 38).craftElevatedCard(palette: p) : nil

    let activeInlineFeedback: (text: String, isError: Bool)? = {
        if let msg = viewModel.ruleFeedbackMessage, !msg.isEmpty { return (msg, viewModel.isRuleFeedbackError) }
        if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty { return (msg, viewModel.isNetworkRecoverError) }
        return nil
    }()

    let modes = RoutingMode.allCases
    let selectedIdx = modes.firstIndex(of: currentMode) ?? 0
    let enabledRules = viewModel.userRules.filter(\.enabled).count
    let modeSummaryText: String = (currentMode == .rule && enabledRules > 0)
        ? localeStore.ui(_Uk.home_mode_desc_rule_count, "count", "\(enabledRules)")
        : localeStore.ui("home.mode_desc.\(currentMode.rawValue)")
    let modeTopRow = flxH4(8, p.ic("arrow.triangle.branch", _fs(25, 1, 22)), p.u(localeStore, _Uk.home_mode_card_title, _fs(27, 2, 21)), flxSpacer(8), flxSegmented(
        labels: modes.map { localeStore.ui("home.mode.\($0.rawValue)") },
        selected: selectedIdx,
        helps: modes.map { localeStore.ui("help.mode_global.\($0.rawValue)") },
        palette: p
    ) { idx in flxTask { await viewModel.setMode(modes[idx]) } })

    let onlinePeers = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
    let meshText = onlinePeers > 0
        ? localeStore.ui(_Uk.home_mesh_online_devices, "count", "\(onlinePeers)")
        : localeStore.ui(_Uk.home_mesh_zero_cta)

    return _flxIntState(0) { st in
        let h = st.wrappedValue
        var items: [AnyView] = [heroCard]
        if let alertStrip { items.append(alertStrip) }
        let aiCount = viewModel.totalActiveAiGovernanceCount
        if aiCount > 0 {
            let isAiHover = h == 1
            items.append(_flxPlainBtn(
                flxH5(8, p.ic("sparkles", _fs(24, 1, 22)), p.dot(29, 5.5), p.n(localeStore.ui(_Uk.home_pill_ai_active, "count", "\(aiCount)"), _fs(24, 1, 21)), flxSpacer(), p.ic("chevron.right", _fs(19, 2, 23)))
                .flxPadH(16).flxFrame(height: 38)
                .craftBoxSurface(fill: isAiHover ? p.rowHoverFill : p.cardSurface, border: p.cardBorder, radius: 12, lineWidth: 0.5)
            ) { viewModel.openSettings(section: .aiModels) }
            .flxHover { st.wrappedValue = $0 ? 1 : (st.wrappedValue == 1 ? 0 : st.wrappedValue) })
        }

        let isRowHovered = h == 2
        let descRow = _flxPlainBtn(
            flxH3(8, flxNumericText(modeSummaryText, 12.5, .regular, isRowHovered ? p.textPrimary : p.textSecondary)
                    .flxLineLimit(2).flxWrap(), flxSpacer(8), flxIcon("chevron.right", 9.5, .semibold, isRowHovered ? p.textSecondary : p.textTertiary))
            .flxPad(6, 5).craftBg(isRowHovered ? p.rowHoverFill : .clear, radius: 7).flxShapeRR(7)
        ) { viewModel.selectPage(.rules) }
        .flxA11yLabel(localeStore.ui(_Uk.nav_rules))
        .flxHover { st.wrappedValue = $0 ? 2 : (st.wrappedValue == 2 ? 0 : st.wrappedValue) }
        let routingRulesCard = flxV2(10, modeTopRow, descRow)
            .flxPad(20, 16).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
        items.append(routingRulesCard)

        let isMeshHovered = h == 3
        var meshItems: [AnyView] = [
            p.ic("laptopcomputer.and.iphone", _fs(25, 1, 22)),
            p.u(localeStore, _Uk.nav_mesh, _fs(27, 2, 21)),
            p.t("·", _fs(25, 0, 23))
        ]
        if onlinePeers > 0 { meshItems.append(p.dot(28, 5.5)) }
        meshItems.append(flxNumericText(meshText, 12.5, .regular, isMeshHovered ? p.textPrimary : p.textSecondary).flxLineLimit(1))
        meshItems.append(flxSpacer(8))
        meshItems.append(flxIcon("chevron.right", 9.5, .semibold, isMeshHovered ? p.textSecondary : p.textTertiary))
        let meshSummaryCard = _flxPlainBtn(
            flxHL(8, meshItems).flxPad(20, 15).flxFillWLead()
                .craftBoxSurface(fill: isMeshHovered ? p.rowHoverFill : p.cardSurface, border: p.cardBorder, radius: 12, lineWidth: 0.5)
                .flxShapeRR(12)
        ) { viewModel.selectPage(.devices) }
        .flxA11yLabel(localeStore.ui(_Uk.nav_mesh))
        .flxHover { st.wrappedValue = $0 ? 3 : (st.wrappedValue == 3 ? 0 : st.wrappedValue) }
        items.append(meshSummaryCard)

        if let fb = activeInlineFeedback {
            items.append(flxH3(6, CraftStatusDot(color: fb.isError ? p.statusRed : p.statusGreen, size: 5.5), flxText(fb.text, 11.5, .medium, fb.isError ? p.statusRed : p.textPrimary).flxLineLimit(1), flxSpacer()).flxPadH(14).flxFrame(height: 30).flxBox(p, 4, 6, 8))
        }

        return flxScroll(.vertical, indicators: false,
            flxVL(16, items).flxPad(.top, 42).flxPadH(28).flxPad(.bottom, 28)
        )
        .flxClip().flxFill().flxFillBg(p.stage)
        .flxOnAppear {
            guard viewModel.connectionPhase == .connected else { return }
            if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty { flxTask { await viewModel.refreshRules() } }
            if viewModel.meshPeers.isEmpty && viewModel.liquidStatus == nil { flxTask { await viewModel.fetchDevicesCollections() } }
            flxTask { await viewModel.fetchActiveExits() }
        }
    }
}
