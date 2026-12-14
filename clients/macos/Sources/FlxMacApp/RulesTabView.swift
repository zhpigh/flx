// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Wave 11B zero-regex fine-grained Rules tab:
/// - Clean 2-column rule list (`RuleRowView`)
/// - Native `.onDrop(of: [.fileURL])` for dragging any `.app` onto the tab to bind an app rule
/// - Built-in 1-line URL/domain tester (`rules.test`) with immediate inline verdict
struct RulesTabView: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var testInput: String = ""
    @State private var isDropTargeted: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            inlineTestBar

            if let feedback = viewModel.ruleFeedbackMessage, !feedback.isEmpty {
                inlineFeedbackPill(message: feedback, isError: viewModel.isRuleFeedbackError)
            }

            if isDropTargeted {
                dropActiveBanner
            }

            if viewModel.userRules.isEmpty {
                emptyRulesState
            } else {
                rulesListCard
                dropHintFooter
            }
        }
        .padding(isDropTargeted ? 4 : 0)
        .background {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(palette.accent.opacity(palette.isDark ? 0.08 : 0.05))
                    .overlay {
                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                            .strokeBorder(
                                palette.accent.opacity(0.65),
                                style: StrokeStyle(lineWidth: 1, dash: [5, 4])
                            )
                    }
            }
        }
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            handleDroppedProviders(providers)
        }
    }

    private var inlineTestBar: some View {
        VStack(alignment: .leading, spacing: 6) {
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
                .frame(height: 28)
                .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .strokeBorder(palette.hairline, lineWidth: 0.5)
                }

                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isTestingRule ? "rules.testing" : "rules.test_btn"),
                    height: 28,
                    horizontalPadding: 10,
                    palette: palette,
                    disabled: viewModel.isTestingRule || testInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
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
    }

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
    }

    private var emptyRulesState: some View {
        HStack(spacing: 8) {
            Image(systemName: "line.3.horizontal.decrease.circle")
                .font(.system(size: 13))
                .foregroundStyle(palette.textTertiary)
            VStack(alignment: .leading, spacing: 2) {
                Text(localeStore.ui("rules.empty_title"))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textPrimary)
                Text(localeStore.ui("rules.empty_hint"))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textSecondary)
            }
            Spacer(minLength: 8)
            CraftBorderedButton(
                title: localeStore.ui("rules.add_btn"),
                systemImage: "plus",
                height: 26,
                horizontalPadding: 10,
                palette: palette
            ) {
                viewModel.openAddRuleSheet()
            }
        }
        .padding(.vertical, 6)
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
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(
            palette.accent.opacity(palette.isDark ? 0.14 : 0.08),
            in: RoundedRectangle(cornerRadius: 8, style: .continuous)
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
        .padding(.top, 2)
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
        .padding(.horizontal, 10)
        .frame(height: 28)
        .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
    }

    private func runInlineTest() {
        let query = testInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return }
        Task { await viewModel.testRule(target: query) }
    }

    private func handleDroppedProviders(_ providers: [NSItemProvider]) -> Bool {
        guard let provider = providers.first(where: {
            $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
        }) else {
            return false
        }
        provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
            let resolvedURL: URL?
            if let data = item as? Data {
                resolvedURL = URL(dataRepresentation: data, relativeTo: nil)
            } else if let url = item as? URL {
                resolvedURL = url
            } else if let nsURL = item as? NSURL {
                resolvedURL = nsURL as URL
            } else {
                resolvedURL = nil
            }
            guard let url = resolvedURL,
                  let appInfo = InstalledAppsScanner.inspectAppBundle(at: url) else {
                return
            }
            let draft = appInfo.toDroppedDraft(includeChildren: true)
            Task { @MainActor in
                viewModel.openAddRuleSheet(withDroppedApp: draft)
            }
        }
        return true
    }
}
