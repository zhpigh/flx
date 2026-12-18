// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Secondary Nodes right-stage card:
/// Collapsible Network Check & Recovery (collapsed by default; zero duplicate Subscriptions Overview or Live Connections).
struct ConnectSubAndDiagCard: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isDiagExpanded: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        networkCheckCard
    }

    private var networkCheckCard: AnyView {
        let p = palette
        var items: [AnyView] = [
            _flxPlainBtn(
                flxHList(alignment: .center, spacing: 8, [
                    flxIcon("stethoscope", 12, .medium, p.textSecondary),
                    flxText(localeStore.ui("nodes.network_check_title"), 13, .semibold, p.textPrimary),
                    flxSpacer(),
                    flxIcon(isDiagExpanded ? "chevron.up" : "chevron.down", 9.5, .semibold, p.textTertiary)
                ]).flxShapeRect()
            ) {
                withAnimation(.easeInOut(duration: 0.15)) { isDiagExpanded.toggle() }
            }
        ]

        if isDiagExpanded {
            let recSub: AnyView
            if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty {
                recSub = flxText(msg, 11.5, .regular, viewModel.isNetworkRecoverError ? p.statusRed : p.statusGreen).flxLineLimit(1)
            } else {
                recSub = flxText(localeStore.ui("recover.hint"), 11.5, .regular, p.textSecondary).flxLineLimit(1)
            }

            let healSub: AnyView
            if let report = viewModel.lastHealReport {
                let txt: String
                if report.state.isVerifiedHealthy {
                    if let rtt = report.verifiedRttMs, rtt > 0 {
                        txt = localeStore.ui("settings.heal_ok", params: ["ms": "\(rtt)"])
                    } else {
                        txt = localeStore.ui("home.exit_ready")
                    }
                } else {
                    txt = localeStore.ui("settings.heal_fail")
                }
                healSub = flxNumericText(txt, 11.5, .regular, report.state.isVerifiedHealthy ? p.statusGreen : p.statusAmber)
            } else {
                healSub = flxText(localeStore.ui("connect.rules_pin"), 11.5, .regular, p.textSecondary).flxLineLimit(1)
            }

            items.append(flxDivider(p.hairline))
            items.append(flxHList(spacing: 12, [
                flxVList(alignment: .leading, spacing: 3, [
                    flxText(localeStore.ui("recover.title"), 12.5, .medium, p.textPrimary),
                    recSub
                ]),
                flxSpacer(8),
                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isRecoveringNetwork ? "recover.running" : "recover.btn"),
                    systemImage: "arrow.triangle.2.circlepath",
                    height: 28,
                    horizontalPadding: 11,
                    palette: p,
                    disabled: viewModel.isRecoveringNetwork
                ) {
                    flxTask { await viewModel.recoverNetwork(reason: .manual) }
                }
            ]))
            items.append(flxDivider(p.hairline))
            items.append(flxHList(spacing: 12, [
                flxVList(alignment: .leading, spacing: 3, [
                    flxText(localeStore.ui("settings.heal_btn"), 12.5, .medium, p.textPrimary),
                    healSub
                ]),
                flxSpacer(8),
                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isHealing ? "settings.healing" : "settings.heal_btn"),
                    systemImage: "wrench.and.screwdriver",
                    height: 28,
                    horizontalPadding: 11,
                    palette: p,
                    disabled: viewModel.isHealing
                ) {
                    flxTask { await viewModel.runSelfHeal() }
                }
            ]))
        }

        return flxVList(alignment: .leading, spacing: 10, items)
            .flxPad(flxEdge(20, 15)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
    }
}
