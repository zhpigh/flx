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

    var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 14) {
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
            .padding(.top, 38)
            .padding(.horizontal, 24)
            .padding(.bottom, 24)
        }
        .clipped()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette.stage)
        .overlay {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(
                        palette.accent.opacity(0.65),
                        style: StrokeStyle(lineWidth: 1.5, dash: [6, 4])
                    )
                    .padding(12)
                    .allowsHitTesting(false)
            }
        }
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            handleDroppedProviders(providers)
        }
        .onAppear {
            if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty {
                Task { await viewModel.refreshRules() }
            }
            if installedApps.isEmpty {
                loadInstalledAppsAsync()
            }
        }
    }

    private var pageHeader: AnyView {
        AnyView(HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Text(localeStore.ui("rules.page_title"))
                    .font(.system(size: 20, weight: .semibold))
                    .tracking(-0.35)
                    .foregroundStyle(palette.textPrimary)

                Text(localeStore.ui("rules.page_subtitle"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
                    .lineLimit(1)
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
        })
    }

    private var rulesListCard: AnyView {
        let total = viewModel.userRules.count
        return AnyView(VStack(spacing: 0) {
            ForEach(Array(viewModel.userRules.enumerated()), id: \.element.id) { idx, rule in
                if idx > 0 {
                    Rectangle()
                        .fill(palette.hairline)
                        .frame(height: 0.5)
                }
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
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .craftElevatedCard(palette: palette, cornerRadius: 12))
    }

    private var emptyRulesCard: AnyView {
        AnyView(VStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(palette.inputFill)
                    .frame(width: 44, height: 44)
                Image(systemName: "line.3.horizontal.decrease.circle")
                    .font(.system(size: 19, weight: .light))
                    .foregroundStyle(palette.textSecondary)
            }

            VStack(spacing: 4) {
                Text(localeStore.ui("rules.empty_title"))
                    .font(.system(size: 14.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)
                Text(localeStore.ui("rules.empty_hint"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 360)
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
        .frame(maxWidth: .infinity)
        .padding(.vertical, 44)
        .padding(.horizontal, 20)
        .craftElevatedCard(palette: palette, cornerRadius: 12))
    }

    private var dropActiveBanner: some View {
        HStack(spacing: 8) {
            Image(systemName: "arrow.down.app")
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.accent)
            Text(localeStore.ui("rules.drop_active"))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary)
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(
            palette.accent.opacity(palette.isDark ? 0.14 : 0.08),
            in: RoundedRectangle(cornerRadius: 9, style: .continuous)
        )
    }

    private var dropHintFooter: some View {
        HStack(spacing: 6) {
            Image(systemName: "arrow.up.arrow.down")
                .font(.system(size: 10))
                .foregroundStyle(palette.textTertiary)
            Text(localeStore.ui("rules.drag_hint"))
                .font(.system(size: 11))
                .foregroundStyle(palette.textTertiary)
            Spacer()
        }
        .padding(.leading, 4)
    }

    private func inlineFeedbackPill(message: String, isError: Bool) -> some View {
        HStack(spacing: 6) {
            CraftStatusDot(color: isError ? palette.statusRed : palette.statusGreen, size: 5.5)
            Text(message)
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(isError ? palette.statusRed : palette.textPrimary)
                .lineLimit(1)
            Spacer()
        }
        .padding(.horizontal, 12)
        .frame(height: 30)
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
