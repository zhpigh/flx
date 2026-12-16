// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Page 2 (`Rules`): Standalone four-layer routing rules workbench decoupled from any single node:
/// - Global header (`Routing Rules` + `+ Add Rule`)
/// - Compact 1-line Rule Tester with transparent 4-layer `MatchedLayer` natural-language capsule
/// - Full `.onDrop(of: [.fileURL])` for dragging any `.app` onto the page
/// - Drag-reorderable global rule rows with hover `···` + `.contextMenu` (zero exposed trash buttons)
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

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var quickTestAppNames: [String] {
        var seen = Set<String>()
        var names: [String] = []
        for rule in viewModel.userRules {
            let candidate: String?
            switch rule.conditionType.lowercased() {
            case "app_process": candidate = rule.conditionValue
            case "process_and_target": candidate = rule.process
            default: candidate = nil
            }
            if let raw = candidate?.trimmingCharacters(in: .whitespacesAndNewlines),
               !raw.isEmpty, seen.insert(raw).inserted {
                names.append(raw)
            }
        }
        for app in installedApps.prefix(16) {
            if seen.insert(app.matchIdentifier).inserted {
                names.append(app.matchIdentifier)
            }
        }
        return names
    }

    var body: AnyView {
        FlxScroll(.vertical, showsIndicators: false) {
            FlxVStack(alignment: .leading, spacing: 14) {
                pageHeader

                RuleTesterCardView(
                    viewModel: viewModel,
                    palette: palette,
                    localeStore: localeStore,
                    testInput: $testInput,
                    selectedTestApp: $selectedTestApp,
                    quickTestAppNames: quickTestAppNames,
                    onRunTest: runInlineTest
                )

                if let feedback = viewModel.ruleFeedbackMessage, !feedback.isEmpty {
                    inlineFeedbackPill(message: feedback, isError: viewModel.isRuleFeedbackError)
                }

                if isDropTargeted {
                    dropActiveBanner
                }

                if viewModel.userRules.isEmpty {
                    emptyRulesCard
                } else {
                    rulesListCard
                    dropHintFooter
                }
            }
            .flxPad(.top, 38)
            .flxPad(.horizontal, 24)
            .flxPad(.bottom, 24)
        }
        .flxClip()
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        .flxFillBg(palette.stage)
        .overlay {
            if isDropTargeted {
                flxRR(12)
                    .strokeBorder(
                        palette.accent.opacity(0.65),
                        style: StrokeStyle(lineWidth: 1.5, dash: [6, 4])
                    )
                    .flxPad(12)
                    .allowsHitTesting(false)
            }
        }
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            handleDroppedProviders(providers)
        }
        .flxOnAppear {
            if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty {
                Task { await viewModel.refreshRules() }
            }
            if installedApps.isEmpty {
                loadInstalledAppsAsync()
            }
        }
    }

    private var pageHeader: AnyView {
        FlxHStack(alignment: .center, spacing: 12) {
            FlxVStack(alignment: .leading, spacing: 3) {
                flxText(localeStore.ui("rules.page_title"), 20, .semibold, palette.textPrimary)
                    .flxTrack(-0.35)

                flxText(localeStore.ui("rules.page_subtitle"), 12, .regular, palette.textSecondary)
                    .flxLineLimit(1)
            }

            Spacer(minLength: 8)

            CraftPrimaryButton(
                title: localeStore.ui("rules.add_btn"),
                systemImage: "plus",
                height: 30,
                horizontalPadding: 12,
                fontSize: 12,
                palette: palette
            ) {
                viewModel.openAddRuleSheet()
            }
        }
    }

    private var rulesListCard: AnyView {
        let total = viewModel.userRules.count
        var rows: [AnyView] = []
        for (idx, rule) in viewModel.userRules.enumerated() {
            if idx > 0 {
                rows.append(flxDivider(palette.hairline))
            }
            rows.append(AnyView(
                RuleRowView(
                    rule: rule,
                    isFirst: idx == 0,
                    isLast: idx == total - 1,
                    isDropTargeted: dropTargetRuleId == rule.id,
                    viewModel: viewModel,
                    palette: palette,
                    localeStore: localeStore
                )
                .onDrag {
                    draggingRuleId = rule.id
                    return NSItemProvider(object: "\(RuleRowDropDelegate.dragPrefix)\(rule.id)" as NSString)
                }
                .onDrop(
                    of: [.plainText],
                    delegate: RuleRowDropDelegate(
                        targetRuleId: rule.id,
                        draggingRuleId: $draggingRuleId,
                        dropTargetRuleId: $dropTargetRuleId
                    ) { sourceId, targetId in
                        Task { _ = await viewModel.moveRule(fromId: sourceId, toId: targetId) }
                    }
                )
            ))
        }
        return flxVList(spacing: 0, rows)
            .flxPad(flxEdge(6, 6))
            .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var emptyRulesCard: AnyView {
        FlxVStack(spacing: 12) {
            FlxZStack {
                flxRR(11)
                    .fill(palette.inputFill)
                    .flxFrame(width: 44, height: 44)
                flxIcon("line.3.horizontal.decrease.circle", 19, .light, palette.textSecondary)
            }

            FlxVStack(spacing: 4) {
                flxText(localeStore.ui("rules.empty_title"), 14.5, .semibold, palette.textPrimary)
                flxText(localeStore.ui("rules.empty_hint"), 12, .regular, palette.textSecondary)
                    .flxTextAlign(.center)
                    .flxFlexFrame(maxWidth: 360)
            }

            CraftBorderedButton(
                title: localeStore.ui("rules.add_btn"),
                systemImage: "plus",
                height: 30,
                horizontalPadding: 14,
                palette: palette
            ) {
                viewModel.openAddRuleSheet()
            }
        }
        .flxFlexFrame(maxWidth: .infinity)
        .flxPad(flxEdge(20, 44))
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var dropActiveBanner: AnyView {
        FlxHStack(spacing: 8) {
            flxIcon("arrow.down.app", 12.5, .medium, palette.accent)
            flxText(localeStore.ui("rules.drop_active"), 12, .medium, palette.textPrimary)
            Spacer()
        }
        .flxPad(flxEdge(12, 9))
        .craftBg(palette.accent.opacity(palette.isDark ? 0.14 : 0.08), radius: 9)
    }

    private var dropHintFooter: AnyView {
        FlxHStack(spacing: 6) {
            flxIcon("arrow.up.arrow.down", 10, .regular, palette.textTertiary)
            flxText(localeStore.ui("rules.drag_hint"), 11, .regular, palette.textTertiary)
            Spacer()
        }
        .flxPad(.leading, 4)
    }

    private func inlineFeedbackPill(message: String, isError: Bool) -> AnyView {
        FlxHStack(spacing: 6) {
            CraftStatusDot(color: isError ? palette.statusRed : palette.statusGreen, size: 5.5)
            flxText(message, 11.5, .medium, isError ? palette.statusRed : palette.textPrimary)
                .flxLineLimit(1)
            Spacer()
        }
        .flxPad(.horizontal, 12)
        .flxFrame(height: 30)
        .craftElevatedCard(palette: palette, cornerRadius: 8)
    }

    private func runInlineTest() {
        let trimmed = testInput.trimmingCharacters(in: .whitespacesAndNewlines)
        let target = trimmed.isEmpty ? "https://example.com" : trimmed
        guard !trimmed.isEmpty || selectedTestApp != nil else { return }
        Task { await viewModel.testRule(target: target, app: selectedTestApp) }
    }

    private func loadInstalledAppsAsync() {
        Task.detached(priority: .utility) {
            let scanned = InstalledAppsScanner.scanInstalledApps()
            await MainActor.run {
                installedApps = scanned
            }
        }
    }

    private func handleDroppedProviders(_ providers: [NSItemProvider]) -> Bool {
        guard let provider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }) else {
            return false
        }
        provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
            let resolvedURL = (item as? Data).flatMap { URL(dataRepresentation: $0, relativeTo: nil) }
                ?? (item as? URL)
                ?? (item as? NSURL).map { $0 as URL }
            guard let url = resolvedURL, let appInfo = InstalledAppsScanner.inspectAppBundle(at: url) else { return }
            let draft = appInfo.toDroppedDraft(includeChildren: true)
            Task { @MainActor in viewModel.openAddRuleSheet(withDroppedApp: draft) }
        }
        return true
    }
}
