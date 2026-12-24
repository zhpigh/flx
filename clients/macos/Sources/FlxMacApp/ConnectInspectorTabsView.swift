// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Secondary Nodes right-stage card:
/// Collapsible Network Check & Recovery (collapsed by default; zero duplicate Subscriptions Overview or Live Connections).
@MainActor @inline(never)
func ConnectSubAndDiagCard(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    return _flxIntState(0) { st in
        let isDiagExpanded = st.wrappedValue != 0
        var items: [AnyView] = [
            _flxPlainBtn(
                flxH4(8, p.ic("stethoscope", _fs(24, 1, 22)), p.u(localeStore, _Uk.nodes_network_check_title, _fs(26, 2, 21)), flxSpacer(), p.ic(isDiagExpanded ? "chevron.up" : "chevron.down", _fs(19, 2, 23))).flxShapeRect()
            ) {
                withAnimation(.easeInOut(duration: 0.15)) { _flxSetBit(st, 1, !isDiagExpanded) }
            }
        ]
        if isDiagExpanded {
            let recSub: AnyView = (viewModel.networkRecoverStatusMessage.flatMap { $0.isEmpty ? nil : $0 }).map {
                flxText($0, 11.5, .regular, viewModel.isNetworkRecoverError ? p.statusRed : p.statusGreen).flxLineLimit(1)
            } ?? p.u(localeStore, _Uk.recover_hint, _fs(23, 0, 22, 1))
            let healSub: AnyView
            if let report = viewModel.lastHealReport {
                let txt: String = report.state.isVerifiedHealthy
                    ? ((report.verifiedRttMs ?? 0) > 0 ? localeStore.ui(_Uk.settings_heal_ok, "ms", "\(report.verifiedRttMs ?? 0)") : localeStore.ui(_Uk.home_exit_ready))
                    : localeStore.ui(_Uk.settings_heal_fail)
                healSub = flxNumericText(txt, 11.5, .regular, report.state.isVerifiedHealthy ? p.statusGreen : p.statusAmber)
            } else {
                healSub = p.u(localeStore, _Uk.connect_rules_pin, _fs(23, 0, 22, 1))
            }
            items.append(p.div())
            items.append(flxH3(12, flxV2(3, p.u(localeStore, _Uk.recover_title, _fs(25, 1, 21)), recSub), flxSpacer(8), p.bt(localeStore.ui(viewModel.isRecoveringNetwork ? "recover.running" : "recover.btn"), "arrow.triangle.2.circlepath", _bf(28, 11, 24, false, viewModel.isRecoveringNetwork)) { await viewModel.recoverNetwork(reason: .manual) }))
            items.append(p.div())
            items.append(flxH3(12, flxV2(3, p.u(localeStore, _Uk.settings_heal_btn, _fs(25, 1, 21)), healSub), flxSpacer(8), p.bt(localeStore.ui(viewModel.isHealing ? "settings.healing" : "settings.heal_btn"), "wrench.and.screwdriver", _bf(28, 11, 24, false, viewModel.isHealing)) { await viewModel.runSelfHeal() }))
        }
        return flxVL(10, items).flxPad(20, 15).flxClip().flxCard(p)
    }
}
