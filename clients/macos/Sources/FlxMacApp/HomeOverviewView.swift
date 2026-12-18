// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 0 (`Home`): Minimalist 3-card overview with unified container grammar:
/// 1. Hero Connection Card (status, master switch, current exit + real latency, connected-only speed)
/// 2. Routing Rules Card (`分流规则` + `规则 / 全局 / 直连` + plain-language summary linking to Rules)
/// 3. Mesh Summary Card (`畅联` single-line summary linking to Devices)
struct HomeOverviewView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var hoveredId: String?

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var currentMode: RoutingMode { viewModel.status?.mode ?? .rule }

    var body: AnyView {
        var items: [AnyView] = [
            AnyView(HomeHeroControlCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
        ]
        if viewModel.status?.pendingTx != nil { items.append(alertStrip) }
        if viewModel.totalActiveAiGovernanceCount > 0 { items.append(aiActiveNoticeStrip) }
        items.append(routingRulesCard)
        items.append(meshSummaryCard)
        if let fb = activeInlineFeedback { items.append(inlineFeedbackRow(fb)) }

        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 16, items)
                .flxPad(.top, 42).flxPad(.horizontal, 28).flxPad(.bottom, 28)
        )
        .flxClip().flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)
        .flxOnAppear {
            guard viewModel.connectionPhase == .connected else { return }
            if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty { flxTask { await viewModel.refreshRules() } }
            if viewModel.meshPeers.isEmpty && viewModel.liquidStatus == nil { flxTask { await viewModel.fetchDevicesCollections() } }
            flxTask { await viewModel.fetchActiveExits() }
        }
    }

    // MARK: - Conditional Strips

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
        ]).flxPad(.horizontal, 14).flxFrame(height: 38).craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var aiActiveNoticeStrip: AnyView {
        let count = viewModel.totalActiveAiGovernanceCount
        let isHovered = hoveredId == "__ai_notice"
        return _flxPlainBtn(
            flxHList(spacing: 8, [
                flxIcon("sparkles", 12, .medium, palette.textSecondary),
                CraftStatusDot(color: palette.statusAmber, size: 5.5),
                flxNumericText(localeStore.ui("home.pill_ai_active", params: ["count": "\(count)"]), 12, .medium, palette.textPrimary),
                flxSpacer(),
                flxIcon("chevron.right", 9.5, .semibold, palette.textTertiary)
            ])
            .flxPad(.horizontal, 16).flxFrame(height: 38)
            .craftBoxSurface(
                fill: isHovered ? palette.rowHoverFill : palette.cardSurface,
                border: palette.cardBorder,
                radius: 12,
                lineWidth: 0.5
            )
        ) {
            viewModel.openSettings(section: .aiModels)
        }.flxHover { setHover("__ai_notice", $0) }
    }

    // MARK: - Card 2: Routing Rules (`分流规则`)

    private var routingRulesCard: AnyView {
        let p = palette
        let modes = RoutingMode.allCases
        let selectedIdx = modes.firstIndex(of: currentMode) ?? 0
        let enabledRules = viewModel.userRules.filter(\.enabled).count
        let isRowHovered = hoveredId == "__rules_row"

        let summaryText: String = {
            if currentMode == .rule && enabledRules > 0 {
                return localeStore.ui("home.mode_desc_rule_count", params: ["count": "\(enabledRules)"])
            }
            return localeStore.ui("home.mode_desc.\(currentMode.rawValue)")
        }()

        let topRow = flxHList(alignment: .center, spacing: 8, [
            flxIcon("arrow.triangle.branch", 12.5, .medium, p.textSecondary),
            flxText(localeStore.ui("home.mode_card_title"), 13.5, .semibold, p.textPrimary),
            flxSpacer(8),
            flxSegmented(
                labels: modes.map { localeStore.ui("home.mode.\($0.rawValue)") },
                selected: selectedIdx,
                helps: modes.map { localeStore.ui("help.mode_global.\($0.rawValue)") },
                palette: p
            ) { idx in
                flxTask { await viewModel.setMode(modes[idx]) }
            }
        ])

        let descRow = _flxPlainBtn(
            flxHList(alignment: .center, spacing: 8, [
                flxNumericText(summaryText, 12.5, .regular, isRowHovered ? p.textPrimary : p.textSecondary)
                    .flxLineLimit(2).flxFixed(horizontal: false, vertical: true),
                flxSpacer(8),
                flxIcon("chevron.right", 9.5, .semibold, isRowHovered ? p.textSecondary : p.textTertiary)
            ])
            .flxPad(flxEdge(6, 5))
            .craftBg(isRowHovered ? p.rowHoverFill : .clear, radius: 7)
            .flxShapeRR(7)
        ) {
            viewModel.selectPage(.rules)
        }
        .flxA11yLabel(localeStore.ui("nav.rules"))
        .flxHover { setHover("__rules_row", $0) }

        return flxVList(alignment: .leading, spacing: 10, [
            topRow,
            descRow
        ])
        .flxPad(flxEdge(20, 16)).flxClip().craftElevatedCard(palette: p, cornerRadius: 12)
    }

    // MARK: - Card 3: Mesh Single-Line Summary (`畅联`)

    private var meshSummaryCard: AnyView {
        let p = palette
        let onlinePeers = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
        let isHovered = hoveredId == "__mesh_card"

        var rowItems: [AnyView] = [
            flxIcon("laptopcomputer.and.iphone", 12.5, .medium, p.textSecondary),
            flxText(localeStore.ui("nav.mesh"), 13.5, .semibold, p.textPrimary),
            flxText("·", 12.5, .regular, p.textTertiary)
        ]
        if onlinePeers > 0 {
            rowItems.append(CraftStatusDot(color: p.statusGreen, size: 5.5))
        }

        let summaryText = onlinePeers > 0
            ? localeStore.ui("home.mesh_online_devices", params: ["count": "\(onlinePeers)"])
            : localeStore.ui("home.mesh_zero_cta")
        rowItems.append(
            flxNumericText(summaryText, 12.5, .regular, isHovered ? p.textPrimary : p.textSecondary)
                .flxLineLimit(1)
        )
        rowItems.append(flxSpacer(8))
        rowItems.append(flxIcon("chevron.right", 9.5, .semibold, isHovered ? p.textSecondary : p.textTertiary))

        return _flxPlainBtn(
            flxHList(alignment: .center, spacing: 8, rowItems)
                .flxPad(flxEdge(20, 15))
                .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                .craftBoxSurface(
                    fill: isHovered ? p.rowHoverFill : p.cardSurface,
                    border: p.cardBorder,
                    radius: 12,
                    lineWidth: 0.5
                )
                .flxShapeRR(12)
        ) {
            viewModel.selectPage(.devices)
        }
        .flxA11yLabel(localeStore.ui("nav.mesh"))
        .flxHover { setHover("__mesh_card", $0) }
    }

    private func inlineFeedbackRow(_ fb: (text: String, isError: Bool)) -> AnyView {
        flxHList(spacing: 6, [
            CraftStatusDot(color: fb.isError ? palette.statusRed : palette.statusGreen, size: 5.5),
            flxText(fb.text, 11.5, .medium, fb.isError ? palette.statusRed : palette.textPrimary).flxLineLimit(1),
            flxSpacer()
        ])
        .flxPad(.horizontal, 14).flxFrame(height: 30)
        .craftBoxSurface(fill: palette.cardSecondary, border: palette.hairline, radius: 8, lineWidth: 0.5)
    }

    private var activeInlineFeedback: (text: String, isError: Bool)? {
        if let msg = viewModel.ruleFeedbackMessage, !msg.isEmpty { return (msg, viewModel.isRuleFeedbackError) }
        if let msg = viewModel.networkRecoverStatusMessage, !msg.isEmpty { return (msg, viewModel.isNetworkRecoverError) }
        return nil
    }

    private func setHover(_ id: String, _ hovering: Bool) {
        hoveredId = hovering ? id : (hoveredId == id ? nil : hoveredId)
    }
}
