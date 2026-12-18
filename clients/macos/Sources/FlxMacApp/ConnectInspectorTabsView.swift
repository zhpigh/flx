// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Secondary Nodes right-stage cards:
/// 1. Subscriptions Overview (humanized title, compact quota + reset line, ultra-thin monochrome progress bar)
/// 2. Collapsible Network Check & Recovery (collapsed by default; zero duplicate Live Connections)
struct ConnectSubAndDiagCard: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isDiagExpanded: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        var cards: [AnyView] = []
        if !viewModel.subscriptions.isEmpty {
            cards.append(subscriptionsOverviewCard)
        }
        cards.append(networkCheckCard)
        return flxVList(alignment: .leading, spacing: 12, cards)
    }

    private var subscriptionsOverviewCard: AnyView {
        let p = palette
        let groupsByRaw = Dictionary(
            uniqueKeysWithValues: viewModel.groupedUserNodes(defaultGroupTitle: localeStore.ui("nodes.default_group"))
                .map { ($0.rawGroup, $0) }
        )

        var rows: [AnyView] = [
            flxHList(alignment: .center, spacing: 8, [
                flxIcon("rectangle.stack", 12, .medium, p.textSecondary),
                flxText(localeStore.ui("nodes.subs_overview_title"), 13, .semibold, p.textPrimary),
                flxNumericText("\(viewModel.subscriptions.count)", 11.5, .medium, p.textTertiary),
                flxSpacer(),
                _flxPlainBtn(
                    flxHList(spacing: 4, [
                        flxText(localeStore.ui("subs.manage"), 11.5, .medium, p.textSecondary),
                        flxIcon("chevron.right", 9, .semibold, p.textTertiary)
                    ]).flxPad(.horizontal, 6).flxFrame(height: 22)
                ) {
                    viewModel.isSubManagerSheetPresented = true
                }
            ])
        ]

        for sub in viewModel.subscriptions {
            let section = groupsByRaw[sub.group]
            let infoNodes = section?.infoNodes ?? []
            let count = section?.nodes.count ?? sub.nodeCount
            let cleanTitle = NodeDisplayFormatter.humanizedSubscriptionTitle(sub.group, localeStore: localeStore)
            let metaLine = formatCompactSubscriptionMeta(subscription: sub, infoNodes: infoNodes, localeStore: localeStore)

            var subBody: [AnyView] = [
                flxHList(alignment: .center, spacing: 6, [
                    flxText(cleanTitle, 12.5, .medium, p.textPrimary).flxLineLimit(1),
                    flxNumericText("· \(count)", 11.5, .regular, p.textTertiary),
                    flxSpacer(),
                    _flxPlainBtn(
                        flxIcon("arrow.clockwise", 11, .medium, p.textSecondary)
                            .flxFrame(width: 22, height: 22)
                    ) {
                        flxTask { await viewModel.refreshSingleSubscription(group: sub.group) }
                    }.flxDisabled(viewModel.isRefreshingSubscriptions || viewModel.connectionPhase == .offline)
                     .flxHelp(localeStore.ui("subs.refresh_one"))
                ])
            ]
            if let metaLine {
                subBody.append(flxNumericText(metaLine, 11, .regular, p.textSecondary).flxLineLimit(1))
            }
            if let ratio = sub.usageRatio {
                subBody.append(CraftThinProgressBar(ratio: ratio, palette: p).flxPad(.top, 2))
            }

            rows.append(flxDivider(p.hairline))
            rows.append(flxVList(alignment: .leading, spacing: 4, subBody).flxPad(.vertical, 2))
        }

        return flxVList(alignment: .leading, spacing: 10, rows)
            .flxPad(flxEdge(20, 16)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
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
                let txt = report.state.isVerifiedHealthy
                    ? localeStore.ui("settings.heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
                    : localeStore.ui("settings.heal_fail")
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
