// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Page 2 (`Rules`): Standalone four-layer routing rules workbench.
struct RulesPageView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var testInput: String = ""
    @State private var selectedTestApp: String?
    @State private var installedApps: [InstalledAppInfo] = []
    @State private var isDropTargeted: Bool = false
    @State private var draggingRuleId: String?
    @State private var dropTargetRuleId: String?

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    private var quickTestAppNames: [String] {
        var seen = Set<String>()
        var names: [String] = []
        for rule in viewModel.userRules {
            let c: String? = rule.conditionType.lowercased() == "app_process" ? rule.conditionValue
                : (rule.conditionType.lowercased() == "process_and_target" ? rule.process : nil)
            if let raw = c?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty, seen.insert(raw).inserted { names.append(raw) }
        }
        for app in installedApps.prefix(16) where seen.insert(app.matchIdentifier).inserted { names.append(app.matchIdentifier) }
        return names
    }

    var body: AnyView {
        var items: [AnyView] = [
            pageHeader,
            RuleTesterCardView(
                viewModel: viewModel, palette: palette, localeStore: localeStore,
                testInput: $testInput, selectedTestApp: $selectedTestApp,
                quickTestAppNames: quickTestAppNames, onRunTest: runInlineTest
            )
        ]
        if let fb = viewModel.ruleFeedbackMessage, !fb.isEmpty { items.append(inlineFeedbackPill(message: fb, isError: viewModel.isRuleFeedbackError)) }
        if isDropTargeted { items.append(dropActiveBanner) }
        if viewModel.userRules.isEmpty { items.append(emptyRulesCard) }
        else { items.append(rulesListCard) }
        if let footer = rulesFooterStrip { items.append(footer) }

        return AnyView(
            flxScroll(.vertical, indicators: false,
                flxVL(14, items).flxPad(.top, 38).flxPadH(24).flxPad(.bottom, 24)
            )
            .flxClip().flxFill().flxFillBg(palette.stage)
            .overlay {
                if isDropTargeted {
                    flxRR(12).strokeBorder(palette.accent.opacity(0.65), style: StrokeStyle(lineWidth: 1.5, dash: [6, 4]))
                        .flxPad(12).allowsHitTesting(false)
                }
            }
            .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { handleDroppedProviders($0) }
            .flxOnAppear {
                if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty { flxTask { await viewModel.refreshRules() } }
                else if viewModel.geoPackStatus == nil { flxTask { await viewModel.refreshGeoPackStatus() } }
                if installedApps.isEmpty { loadInstalledAppsAsync() }
            }
        )
    }

    private var pageHeader: AnyView {
        flxHL(12, [
            flxVL(3, [
                flxUi(localeStore, "rules.page_title", 20, .semibold, palette.textPrimary).flxTrack(-0.35),
                flxUi(localeStore, "rules.page_subtitle", 12, .regular, palette.textSecondary).flxLineLimit(1)
            ]),
            flxSpacer(8),
            CraftBorderedButton(title: localeStore.ui("brain.ondemand.ask_rule"), systemImage: "sparkles", height: 32, horizontalPadding: 12, palette: palette) {
                if viewModel.requestOnDemandAiFeature() { viewModel.openCommandPalette() }
            },
            CraftPrimaryButton(title: localeStore.ui("rules.add_btn"), systemImage: "plus", height: 32, horizontalPadding: 14, fontSize: 12, palette: palette) {
                viewModel.openAddRuleSheet()
            }
        ])
    }

    private var rulesListCard: AnyView {
        let total = viewModel.userRules.count
        var rows: [AnyView] = []
        for (idx, rule) in viewModel.userRules.enumerated() {
            if idx > 0 { rows.append(flxDivider(palette.hairline)) }
            rows.append(AnyView(
                RuleRowView(
                    rule: rule, isFirst: idx == 0, isLast: idx == total - 1,
                    isDropTargeted: dropTargetRuleId == rule.id, viewModel: viewModel, palette: palette, localeStore: localeStore
                )
                .onDrag { draggingRuleId = rule.id; return NSItemProvider(object: "\(RuleRowDropDelegate.dragPrefix)\(rule.id)" as NSString) }
                .onDrop(of: [.plainText], delegate: RuleRowDropDelegate(targetRuleId: rule.id, draggingRuleId: $draggingRuleId, dropTargetRuleId: $dropTargetRuleId) { src, dst in
                    flxTask { _ = await viewModel.moveRule(fromId: src, toId: dst) }
                })
            ))
        }
        return flxVList(spacing: 0, rows).flxPad(6, 6).craftElevatedCard(palette: palette)
    }

    private var emptyRulesCard: AnyView {
        flxVList(spacing: 12, [
            flxZList([
                AnyView(flxRR(10).fill(palette.cardSecondary)).flxFrame(width: 44, height: 44),
                flxIcon("line.3.horizontal.decrease.circle", 19, .light, palette.textSecondary)
            ]),
            flxVList(spacing: 4, [
                flxUi(localeStore, "rules.empty_title", 14.5, .semibold, palette.textPrimary),
                flxUi(localeStore, "rules.empty_hint", 12, .regular, palette.textSecondary).flxTextAlign(.center).flxFlexFrame(maxWidth: 360)
            ]),
            flxHList(spacing: 10, [
                CraftPrimaryButton(
                    title: localeStore.ui("rules.apply_recommended_btn"),
                    systemImage: "sparkles",
                    height: 32,
                    horizontalPadding: 14,
                    fontSize: 12,
                    palette: palette,
                    disabled: viewModel.wave3031.isApplyingRecommendedRules
                ) {
                    flxTask { _ = await viewModel.applyRecommendedSplitRules() }
                },
                CraftBorderedButton(title: localeStore.ui("rules.add_btn"), systemImage: "plus", height: 32, horizontalPadding: 14, palette: palette) {
                    viewModel.openAddRuleSheet()
                }
            ])
        ]).flxFlexFrame(maxWidth: .infinity).flxPad(20, 44).craftElevatedCard(palette: palette)
    }

    private var dropActiveBanner: AnyView {
        flxHList(spacing: 8, [
            flxIcon("arrow.down.app", 12.5, .medium, palette.accent),
            flxUi(localeStore, "rules.drop_active", 12, .medium, palette.textPrimary),
            flxSpacer()
        ]).flxPad(12, 9).craftBg(palette.accent.opacity(palette.isDark ? 0.14 : 0.08), radius: 9)
    }

    private var rulesFooterStrip: AnyView? {
        var rows: [AnyView] = []
        if !viewModel.userRules.isEmpty {
            var hintItems: [AnyView] = [
                flxIcon("arrow.up.arrow.down", 10, .regular, palette.textTertiary),
                flxUi(localeStore, "rules.drag_hint", 11, .regular, palette.textTertiary)
            ]
            let exitCount = viewModel.distinctEnabledRuleOutboundTargets.count
            if exitCount >= 2 {
                hintItems.append(flxText("·", 11, .regular, palette.textTertiary))
                hintItems.append(flxNumericText(localeStore.ui("rules.mn_active_exits_hint", params: ["count": "\(exitCount)"]), 11, .regular, palette.textSecondary))
            }
            hintItems.append(flxSpacer())
            rows.append(flxHList(spacing: 6, hintItems))
        }
        if let geo = viewModel.geoPackStatus, let geoText = geo.formattedStatusHint(localeStore: localeStore) {
            let dotColor: Color = geo.recoveredFromBackup ? palette.statusAmber : (geo.isHotReloaded ? palette.statusGreen : palette.textTertiary)
            rows.append(flxHList(spacing: 6, [
                CraftStatusDot(color: dotColor, size: 5),
                flxNumericText(geoText, 11, .regular, palette.textTertiary).flxLineLimit(1),
                flxSpacer()
            ]))
        }
        guard !rows.isEmpty else { return nil }
        return flxVL(5, rows).flxPad(.leading, 4)
    }

    private func inlineFeedbackPill(message: String, isError: Bool) -> AnyView {
        flxHList(spacing: 6, [
            CraftStatusDot(color: isError ? palette.statusRed : palette.statusGreen, size: 5.5),
            flxText(message, 11.5, .medium, isError ? palette.statusRed : palette.textPrimary).flxLineLimit(1),
            flxSpacer()
        ]).flxPadH(12).flxFrame(height: 30).craftElevatedCard(palette: palette, cornerRadius: 8)
    }

    private func runInlineTest() {
        let trimmed = testInput.trimmingCharacters(in: .whitespacesAndNewlines)
        let target = trimmed.isEmpty ? "https://github.com" : trimmed
        guard !trimmed.isEmpty || selectedTestApp != nil else { return }
        flxTask { await viewModel.testRule(target: target, app: selectedTestApp) }
    }

    private func loadInstalledAppsAsync() {
        Task.detached(priority: .utility) {
            let scanned = InstalledAppsScanner.scanInstalledApps()
            await MainActor.run { installedApps = scanned }
        }
    }

    private func handleDroppedProviders(_ providers: [NSItemProvider]) -> Bool {
        guard let provider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }) else {
            viewModel.reportInvalidDroppedApp()
            return false
        }
        provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
            let resolvedURL = (item as? Data).flatMap { URL(dataRepresentation: $0, relativeTo: nil) }
                ?? (item as? URL) ?? (item as? NSURL).map { $0 as URL }
            Task { @MainActor in
                guard let url = resolvedURL else {
                    viewModel.reportInvalidDroppedApp()
                    return
                }
                _ = await viewModel.createRuleFromDroppedFileURL(url)
            }
        }
        return true
    }
}
