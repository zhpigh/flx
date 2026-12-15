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
        AnyView(VStack(alignment: .leading, spacing: 8) {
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
                        .onSubmit(onRunTest)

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
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 7)
                .help(localeStore.ui("rules.test_app_picker_help"))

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
                HStack(spacing: 7) {
                    matchedLayerCapsule(layer)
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
        .craftElevatedCard(palette: palette, cornerRadius: 11))
    }

    private func matchedLayerCapsule(_ layer: MatchedLayer) -> AnyView {
        let tint: Color
        switch layer {
        case .antiSelfLockout: tint = palette.statusAmber
        case .nodePolicy: tint = palette.accent
        case .userRule: tint = palette.statusGreen
        case .globalDefault: tint = palette.textSecondary
        }
        return AnyView(HStack(spacing: 4) {
            CraftStatusDot(color: tint, size: 5)
            Text(viewModel.humanMatchedLayerLabel(layer))
                .font(.system(size: 10.5, weight: .semibold))
                .foregroundStyle(tint)
                .lineLimit(1)
        }
        .padding(.horizontal, 7)
        .frame(height: 20)
        .background(tint.opacity(palette.isDark ? 0.14 : 0.10), in: Capsule())
        .overlay {
            Capsule()
                .strokeBorder(tint.opacity(0.28), lineWidth: 0.5)
        }
        .fixedSize())
    }

    private func appPickerButton(title: String, value: String?) -> some View {
        Button { selectedTestApp = value } label: {
            selectedTestApp == value ? AnyView(Label(title, systemImage: "checkmark")) : AnyView(Text(title))
        }
    }
}
