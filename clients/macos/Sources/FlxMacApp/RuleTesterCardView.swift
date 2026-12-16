// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Compact 1-line Live Rule Tester card for `RulesPageView`:
/// - Input any URL, domain, IP, or API endpoint (`api.openai.com:443/v1`) + optional App picker
/// - Renders transparent 4-layer `MatchedLayer` natural-language capsule + matched rule + final exit node
struct RuleTesterCardView: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @Binding var testInput: String
    @Binding var selectedTestApp: String?
    let quickTestAppNames: [String]
    let onRunTest: () -> Void

    private var canRunTest: Bool {
        guard !viewModel.isTestingRule else { return false }
        let hasText = !testInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return hasText || selectedTestApp != nil
    }

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 8) {
            FlxHStack(spacing: 8) {
                FlxHStack(spacing: 6) {
                    flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary)

                    TextField(localeStore.ui("rules.test_placeholder"), text: $testInput)
                        .flxPlainTextField()
                        .flxSetFont(flxFont(12))
                        .flxFg(palette.textPrimary)
                        .ltrTechnicalField()
                        .onSubmit(onRunTest)

                    if !testInput.isEmpty {
                        FlxBtn {
                            testInput = ""
                            viewModel.lastRuleTestResult = nil
                            viewModel.lastRuleTestError = nil
                        } label: {
                            flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)
                        }
                    }
                }
                .flxPad(.horizontal, 10)
                .flxFrame(height: 30)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7)

                Menu {
                    appPickerButton(title: localeStore.ui("rules.test_app_all"), value: nil)
                    if !quickTestAppNames.isEmpty {
                        Divider()
                        ForEach(quickTestAppNames, id: \.self) { appName in
                            appPickerButton(title: appName, value: appName)
                        }
                    }
                } label: {
                    FlxHStack(spacing: 4) {
                        flxIcon("app", 11, .regular, selectedTestApp == nil ? palette.textTertiary : palette.accent)
                        flxText(selectedTestApp ?? localeStore.ui("rules.test_app_all"), 11.5, .medium, selectedTestApp == nil ? palette.textSecondary : palette.textPrimary)
                            .flxLineLimit(1)
                    }
                }
                .flxBorderlessMenu()
                .fixedSize()
                .flxPad(.horizontal, 9)
                .flxFrame(height: 30)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7)
                .flxHelp(localeStore.ui("rules.test_app_picker_help"))

                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isTestingRule ? "rules.testing" : "rules.test_btn"),
                    height: 30,
                    horizontalPadding: 11,
                    palette: palette,
                    disabled: !canRunTest,
                    action: onRunTest
                )
            }

            if let result = viewModel.lastRuleTestResult {
                let layer = viewModel.resolvedMatchedLayer(for: result)
                FlxHStack(spacing: 7) {
                    matchedLayerCapsule(layer)
                    flxText(viewModel.formatRuleTestVerdict(result), 11.5, .regular, result.failClosed ? palette.statusAmber : palette.textSecondary)
                        .flxLineLimit(2)
                        .flxFixed(horizontal: false, vertical: true)
                }
                .flxPad(.leading, 2)
            } else if let errorText = viewModel.lastRuleTestError, !errorText.isEmpty {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusRed, size: 5.5)
                    flxText(errorText, 11.5, .regular, palette.statusRed)
                        .flxLineLimit(2)
                }
                .flxPad(.leading, 2)
            }
        }
        .flxPad(12)
        .craftElevatedCard(palette: palette, cornerRadius: 11)
    }

    private func matchedLayerCapsule(_ layer: MatchedLayer) -> AnyView {
        let tint: Color
        switch layer {
        case .antiSelfLockout: tint = palette.statusAmber
        case .nodePolicy: tint = palette.accent
        case .userRule: tint = palette.statusGreen
        case .globalDefault: tint = palette.textSecondary
        }
        return AnyView(FlxHStack(spacing: 4) {
            CraftStatusDot(color: tint, size: 5)
            flxText(viewModel.humanMatchedLayerLabel(layer), 10.5, .semibold, tint)
                .flxLineLimit(1)
        }
        .flxPad(.horizontal, 7)
        .flxFrame(height: 20)
        .craftCapsuleSurface(fill: tint.opacity(palette.isDark ? 0.14 : 0.10), border: tint.opacity(0.28), lineWidth: 0.5)
        .fixedSize())
    }

    private func appPickerButton(title: String, value: String?) -> some View {
        Button { selectedTestApp = value } label: {
            selectedTestApp == value ? AnyView(Label(title, systemImage: "checkmark")) : AnyView(Text(title))
        }
    }
}
