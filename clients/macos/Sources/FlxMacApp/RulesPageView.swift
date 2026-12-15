// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Page 2 (`Rules`): Standalone global routing rules workbench completely decoupled from any single node:
/// - Global header (`Routing Rules` + `Applies globally · Never lost when switching default nodes` + `+ Add Rule`)
/// - Compact 1-line Rule Tester (paste any URL/domain + optional App picker -> 1-second match verdict)
/// - Full `.onDrop(of: [.fileURL])` for dragging any `.app` onto the page
/// - Clean global rule rows (object -> auto-region / direct / block + toggle + delete)
struct RulesPageView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var testInput: String = ""
    @State private var selectedTestApp: String?
    @State private var installedApps: [InstalledAppInfo] = []
    @State private var isDropTargeted: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var canRunTest: Bool {
        guard !viewModel.isTestingRule else { return false }
        let hasText = !testInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return hasText || selectedTestApp != nil
    }

    private var quickTestAppNames: [String] {
        var seen = Set<String>()
        var names: [String] = []
        for rule in viewModel.userRules where rule.conditionType.lowercased() == "app_process" {
            let candidate = rule.conditionValue.trimmingCharacters(in: .whitespacesAndNewlines)
            if !candidate.isEmpty && seen.insert(candidate).inserted {
                names.append(candidate)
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
                compactRuleTestCard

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

    // MARK: - Header

    private var pageHeader: some View {
        HStack(alignment: .center, spacing: 12) {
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
        }
    }

    // MARK: - 1-Line Compact Rule Tester

    private var compactRuleTestCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.textTertiary)

                    TextField(localeStore.ui("rules.test_placeholder"), text: $testInput)
                        .textFieldStyle(.plain)
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textPrimary)
                        .ltrTechnicalField()
                        .onSubmit {
                            runInlineTest()
                        }

                    if !testInput.isEmpty {
                        Button {
                            testInput = ""
                            viewModel.lastRuleTestResult = nil
                            viewModel.lastRuleTestError = nil
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.system(size: 11))
                                .foregroundStyle(palette.textTertiary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 10)
                .frame(height: 30)
                .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .strokeBorder(palette.hairline, lineWidth: 0.5)
                }

                Menu {
                    appPickerButton(title: localeStore.ui("rules.test_app_all"), value: nil)
                    if !quickTestAppNames.isEmpty {
                        Divider()
                        ForEach(quickTestAppNames, id: \.self) { appName in
                            appPickerButton(title: appName, value: appName)
                        }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "app")
                            .font(.system(size: 11))
                            .foregroundStyle(selectedTestApp == nil ? palette.textTertiary : palette.accent)
                        Text(selectedTestApp ?? localeStore.ui("rules.test_app_all"))
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(selectedTestApp == nil ? palette.textSecondary : palette.textPrimary)
                            .lineLimit(1)
                    }
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .padding(.horizontal, 9)
                .frame(height: 30)
                .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                }
                .help(localeStore.ui("rules.test_app_picker_help"))

                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isTestingRule ? "rules.testing" : "rules.test_btn"),
                    height: 30,
                    horizontalPadding: 11,
                    palette: palette,
                    disabled: !canRunTest
                ) {
                    runInlineTest()
                }
            }

            if let result = viewModel.lastRuleTestResult {
                HStack(spacing: 6) {
                    CraftStatusDot(
                        color: result.failClosed ? palette.statusAmber : palette.statusGreen,
                        size: 5.5
                    )
                    Text(viewModel.formatRuleTestVerdict(result))
                        .font(.system(size: 11.5))
                        .foregroundStyle(result.failClosed ? palette.statusAmber : palette.textSecondary)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.leading, 2)
            } else if let errorText = viewModel.lastRuleTestError, !errorText.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusRed, size: 5.5)
                    Text(errorText)
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusRed)
                        .lineLimit(2)
                }
                .padding(.leading, 2)
            }
        }
        .padding(12)
        .craftElevatedCard(palette: palette, cornerRadius: 11)
    }

    // MARK: - Rules List & Empty State

    private var rulesListCard: some View {
        VStack(spacing: 0) {
            ForEach(Array(viewModel.userRules.enumerated()), id: \.element.id) { idx, rule in
                if idx > 0 {
                    Rectangle()
                        .fill(palette.hairline)
                        .frame(height: 0.5)
                }
                RuleRowView(
                    rule: rule,
                    viewModel: viewModel,
                    palette: palette,
                    localeStore: localeStore
                )
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 6)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var emptyRulesCard: some View {
        VStack(spacing: 12) {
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
        .craftElevatedCard(palette: palette, cornerRadius: 12)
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
            Image(systemName: "square.and.arrow.down")
                .font(.system(size: 10.5))
                .foregroundStyle(palette.textTertiary)
            Text(localeStore.ui("rules.drop_hint"))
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

    // MARK: - Actions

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

    private func appPickerButton(title: String, value: String?) -> some View {
        Button { selectedTestApp = value } label: {
            selectedTestApp == value ? AnyView(Label(title, systemImage: "checkmark")) : AnyView(Text(title))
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
