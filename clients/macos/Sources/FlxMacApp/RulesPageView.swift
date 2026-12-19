// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

@MainActor private var _flxCachedInstalledApps: [InstalledAppInfo] = []

/// Page 2 (`Rules`): Standalone four-layer routing rules workbench.
@MainActor @inline(never)
func RulesPageView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let pageHeader = flxH4(12, flxV2(3, palette.u(localeStore, _Uk.rules_page_title, _fs(40, 2, 21)).flxTrack(-0.35), palette.u(localeStore, _Uk.rules_page_subtitle, _fs(24, 0, 22, 1))), flxSpacer(8), palette.ub(localeStore, _Uk.brain_ondemand_ask_rule, "sparkles", _bf(32, 12, 24, false, false)) {
        if viewModel.requestOnDemandAiFeature() { viewModel.openCommandPalette() }
    }, palette.upb(localeStore, _Uk.rules_add_btn, "plus", _bf(32, 14, 24, false, false)) {
        viewModel.openAddRuleSheet()
    })

    let autoEvolveSummaryCard: AnyView? = {
        guard let snap = viewModel.autoEvolveStatus, snap.shouldDisplayCard else { return nil }
        let p = palette
        var rows: [AnyView] = [
            flxH3(8,
                flxV2(2,
                    flxH2(6,
                        p.ic("arrow.triangle.branch", _fs(22, 1, 22)),
                        p.n(localeStore.ui(_Uk.rules_evolve_title, "count", "\(snap.entries.count)"), _fs(24, 2, 21, 1))
                    ),
                    p.u(localeStore, "rules.evolve_human_priority", _fs(21, 0, 23, 1))
                ),
                flxSpacer(8),
                p.ubt(localeStore, "rules.evolve_reset_btn", "arrow.counterclockwise", _bf(26, 10, 22, false, viewModel.isResettingAutoEvolve)) {
                    _ = await viewModel.resetAutoEvolveLearning()
                }
            )
        ]
        for entry in snap.displayedEntries {
            let exitLabel = viewModel.humanizedRuleOutboundLabel(for: entry.bestExit)
            let metaParts = [entry.ladderTier, entry.formattedTtfbText].filter { !$0.isEmpty }.joined(separator: " · ")
            rows.append(p.div())
            rows.append(flxH3(8, flxH2(6, p.m(entry.target, _fs(22, 1, 21, 5)), p.t("→ \(exitLabel)", _fs(22, 0, 22, 1))), flxSpacer(8), p.n(metaParts, _fs(21, 0, 23, 5))).flxPad(0, 3))
        }
        if snap.overflowEntryCount > 0 {
            rows.append(p.n(localeStore.ui(_Uk.rules_evolve_more_hint, "count", "\(snap.overflowEntryCount)"), _fs(21, 0, 23)).flxPad(.top, 2))
        }
        return flxVL(6, rows).flxCard(p, 12, 10)
    }()

    let rulesFooterStrip: AnyView? = {
        var rows: [AnyView] = []
        if !viewModel.userRules.isEmpty {
            var hintItems: [AnyView] = [palette.ic("arrow.up.arrow.down", _fs(20, 0, 23)), palette.u(localeStore, _Uk.rules_drag_hint, _fs(22, 0, 23))]
            let exitCount = viewModel.distinctEnabledRuleOutboundTargets.count
            if exitCount >= 2 {
                hintItems.append(palette.t("·", _fs(22, 0, 23)))
                hintItems.append(palette.n(localeStore.ui(_Uk.rules_mn_active_exits_hint, "count", "\(exitCount)"), _fs(22, 0, 22)))
            }
            hintItems.append(flxSpacer())
            rows.append(flxHL(6, hintItems))
        }
        if let geo = viewModel.geoPackStatus, let geoText = geo.formattedStatusHint(localeStore: localeStore) {
            let dotColor: Color = geo.recoveredFromBackup ? palette.statusAmber : (geo.isHotReloaded ? palette.statusGreen : palette.textTertiary)
            rows.append(flxH3(6, CraftStatusDot(color: dotColor, size: 5), palette.n(geoText, _fs(22, 0, 23, 1)), flxSpacer()))
        }
        return rows.isEmpty ? nil : flxVL(5, rows).flxPad(.leading, 4)
    }()

    return _flxBagState { bag in
        let b = bag.wrappedValue
        let isDropTargeted = (b.i & 1) != 0
        let testInputBinding = Binding<String>(get: { bag.wrappedValue.s0 }, set: { bag.wrappedValue.s0 = $0 })
        let selectedAppBinding = Binding<String?>(
            get: { bag.wrappedValue.s1.isEmpty ? nil : bag.wrappedValue.s1 },
            set: { bag.wrappedValue.s1 = $0 ?? "" }
        )
        let draggingBinding = Binding<String?>(
            get: { bag.wrappedValue.s2.isEmpty ? nil : bag.wrappedValue.s2 },
            set: { bag.wrappedValue.s2 = $0 ?? "" }
        )
        let dropTargetBinding = Binding<String?>(
            get: { bag.wrappedValue.s3.isEmpty ? nil : bag.wrappedValue.s3 },
            set: { bag.wrappedValue.s3 = $0 ?? "" }
        )
        let dropBoolBinding = Binding<Bool>(
            get: { (bag.wrappedValue.i & 1) != 0 },
            set: { bag.wrappedValue.i = $0 ? (bag.wrappedValue.i | 1) : (bag.wrappedValue.i & ~1) }
        )

        var seen = Set<String>()
        var quickTestAppNames: [String] = []
        for rule in viewModel.userRules {
            let c: String? = _flxLow(rule.conditionType) == "app_process" ? rule.conditionValue : (_flxLow(rule.conditionType) == "process_and_target" ? rule.process : nil)
            if let raw = c?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty, seen.insert(raw).inserted { quickTestAppNames.append(raw) }
        }
        for app in _flxCachedInstalledApps.prefix(16) where seen.insert(app.matchIdentifier).inserted { quickTestAppNames.append(app.matchIdentifier) }

        var items: [AnyView] = [
            pageHeader,
            RuleTesterCardView(
                viewModel: viewModel, palette: palette, localeStore: localeStore,
                testInput: testInputBinding, selectedTestApp: selectedAppBinding,
                quickTestAppNames: quickTestAppNames
            ) {
                let trimmed = _flxTrim(bag.wrappedValue.s0)
                let app = bag.wrappedValue.s1.isEmpty ? nil : bag.wrappedValue.s1
                guard !trimmed.isEmpty || app != nil else { return }
                flxTask { await viewModel.testRule(target: trimmed.isEmpty ? "https://github.com" : trimmed, app: app) }
            }
        ]
        if let fb = viewModel.ruleFeedbackMessage, !fb.isEmpty {
            let isErr = viewModel.isRuleFeedbackError
            items.append(flxH3(6, CraftStatusDot(color: isErr ? palette.statusRed : palette.statusGreen, size: 5.5), flxText(fb, 11.5, .medium, isErr ? palette.statusRed : palette.textPrimary).flxLineLimit(1), flxSpacer()).flxPadH(12).flxFrame(height: 30).craftElevatedCard(palette: palette, cornerRadius: 8))
        }
        if isDropTargeted {
            items.append(flxH3(8, palette.ic("arrow.down.app", _fs(25, 1, 25)), palette.u(localeStore, _Uk.rules_drop_active, _fs(24, 1, 21)), flxSpacer()).flxPad(12, 9).craftBg(palette.accent.opacity(palette.isDark ? 0.14 : 0.08), radius: 9))
        }
        if viewModel.userRules.isEmpty {
            items.append(flxVC3(12, flxZList([
                AnyView(flxRR(10).fill(palette.cardSecondary)).flxFrame(width: 44, height: 44),
                palette.ic("line.3.horizontal.decrease.circle", _fs(38, 4, 22))
            ]), flxVC2(4, palette.u(localeStore, _Uk.rules_empty_title, _fs(29, 2, 21)), palette.u(localeStore, _Uk.rules_empty_hint, _fs(24, 0, 22)).flxTextAlign(.center).flxFlexFrame(maxWidth: 360)), flxH2(10, palette.upbt(localeStore, _Uk.rules_apply_recommended_btn, "sparkles", _bf(32, 14, 24, false, viewModel.wave3031.isApplyingRecommendedRules)) { _ = await viewModel.applyRecommendedSplitRules() }, palette.ub(localeStore, _Uk.rules_add_btn, "plus", _bf(32, 14, 24, false, false)) {
                viewModel.openAddRuleSheet()
            })).flxFlexFrame(maxWidth: .infinity).flxCard(palette, 20, 44))
        } else {
            let total = viewModel.userRules.count
            var rows: [AnyView] = []
            for (idx, rule) in viewModel.userRules.enumerated() {
                if idx > 0 { rows.append(palette.div()) }
                rows.append(AnyView(
                    RuleRowView(rule: rule, isFirst: idx == 0, isLast: idx == total - 1, isDropTargeted: b.s3 == rule.id, viewModel: viewModel, palette: palette, localeStore: localeStore)
                        .onDrag { bag.wrappedValue.s2 = rule.id; return NSItemProvider(object: "\(RuleRowDropDelegate.dragPrefix)\(rule.id)" as NSString) }
                        .onDrop(of: [.plainText], delegate: RuleRowDropDelegate(targetRuleId: rule.id, draggingRuleId: draggingBinding, dropTargetRuleId: dropTargetBinding) { src, dst in
                            flxTask { _ = await viewModel.moveRule(fromId: src, toId: dst) }
                        })
                ))
            }
            items.append(flxVC(0, rows).flxCard(palette, 6, 6))
        }
        if let evolveCard = autoEvolveSummaryCard { items.append(evolveCard) }
        if let footer = rulesFooterStrip { items.append(footer) }

        return AnyView(
            flxScroll(.vertical, indicators: false, flxVL(14, items).flxPad(.top, 38).flxPadH(24).flxPad(.bottom, 24))
                .flxClip().flxFill().flxFillBg(palette.stage)
                .overlay {
                    if isDropTargeted {
                        flxRR(12).strokeBorder(palette.accent.opacity(0.65), style: StrokeStyle(lineWidth: 1.5, dash: [6, 4])).flxPad(12).allowsHitTesting(false)
                    }
                }
                .onDrop(of: [.fileURL], isTargeted: dropBoolBinding) { providers in
                    guard let provider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }) else {
                        viewModel.reportInvalidDroppedApp(); return false
                    }
                    provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                        let resolvedURL = (item as? Data).flatMap { URL(dataRepresentation: $0, relativeTo: nil) } ?? (item as? URL) ?? (item as? NSURL).map { $0 as URL }
                        flxTask { @MainActor in
                            guard let url = resolvedURL else { viewModel.reportInvalidDroppedApp(); return }
                            _ = await viewModel.createRuleFromDroppedFileURL(url)
                        }
                    }
                    return true
                }
                .flxOnAppear {
                    if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty { flxTask { await viewModel.refreshRules() } }
                    else {
                        if viewModel.geoPackStatus == nil { flxTask { await viewModel.refreshGeoPackStatus() } }
                        if viewModel.autoEvolveStatus == nil { flxTask { await viewModel.refreshAutoEvolveStatus() } }
                    }
                    if _flxCachedInstalledApps.isEmpty {
                        Task.detached(priority: .utility) {
                            let scanned = InstalledAppsScanner.scanInstalledApps()
                            await MainActor.run { _flxCachedInstalledApps = scanned; bag.wrappedValue.i ^= 2 }
                        }
                    }
                }
        )
    }
}
