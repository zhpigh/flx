// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Compact 1-line Live Rule Tester card for `RulesPageView`.
@MainActor @inline(never)
func RuleTesterCardView(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    testInput: Binding<String>,
    selectedTestApp: Binding<String?>,
    quickTestAppNames: [String],
    onRunTest: @escaping () -> Void
) -> AnyView {
    let inputVal = testInput.wrappedValue
    let appVal = selectedTestApp.wrappedValue
    let canRunTest = !viewModel.isTestingRule && (!inputVal.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || appVal != nil)

    var inputRow: [AnyView] = [
        flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary),
        flxTextField(localeStore.ui("rules.test_placeholder"), text: testInput, color: palette.textPrimary, onSubmit: onRunTest).ltrTechnicalField()
    ]
    if !inputVal.isEmpty {
        inputRow.append(_flxPlainBtn(flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)) {
            testInput.wrappedValue = ""; viewModel.lastRuleTestResult = nil; viewModel.lastRuleTestError = nil
        })
    }
    var appItems: [FlxMenuItem] = [
        .item(localeStore.ui("rules.test_app_all"), icon: appVal == nil ? "checkmark" : nil) { selectedTestApp.wrappedValue = nil }
    ]
    if !quickTestAppNames.isEmpty {
        appItems.append(.divider)
        for name in quickTestAppNames {
            appItems.append(.item(name, icon: appVal == name ? "checkmark" : nil) { selectedTestApp.wrappedValue = name })
        }
    }
    let menuBtn = flxMenu(appItems, label: flxHList(spacing: 4, [
        flxText(appVal ?? localeStore.ui("rules.test_app_all"), 11.5, .medium, appVal == nil ? palette.textSecondary : palette.textPrimary).flxLineLimit(1),
        flxIcon("chevron.up.chevron.down", 9, .medium, palette.textTertiary)
    ]), fixed: true)
    .flxPadH(8).flxFrame(height: 28)
    .flxHelp(localeStore.ui("rules.test_app_picker_help"))

    let testBtn = _flxPlainBtn(
        flxUi(localeStore, viewModel.isTestingRule ? "rules.testing" : "rules.test_btn", 11.5, .medium, canRunTest ? palette.textPrimary : palette.textTertiary)
            .flxLineLimit(1)
            .flxPadH(10).flxFrame(height: 26)
            .craftBg(canRunTest ? palette.cardSecondary : .clear, radius: 6)
            .flxShapeRR(6),
        action: onRunTest
    )
    .flxDisabled(!canRunTest)
    .flxFixed(horizontal: true, vertical: true)

    let unifiedBar = flxHList(spacing: 8, [
        flxHList(spacing: 6, inputRow),
        Rectangle().fill(palette.hairline).flxFrame(width: 0.5, height: 18),
        menuBtn,
        Rectangle().fill(palette.hairline).flxFrame(width: 0.5, height: 18),
        testBtn
    ])
    .flxPad(.leading, 12).flxPad(.trailing, 6).flxFrame(height: 38)
    .craftElevatedCard(palette: palette, cornerRadius: 10)

    var rows: [AnyView] = [unifiedBar]
    if let result = viewModel.lastRuleTestResult {
        let layer = viewModel.resolvedMatchedLayer(for: result)
        let tint: Color = layer == .antiSelfLockout ? palette.statusAmber : (layer == .nodePolicy ? palette.accent : (layer == .userRule ? palette.statusGreen : palette.textSecondary))
        let capsule = flxHList(spacing: 4, [
            CraftStatusDot(color: tint, size: 5),
            flxText(viewModel.humanMatchedLayerLabel(layer), 10.5, .semibold, tint).flxLineLimit(1)
        ]).flxPadH(7).flxFrame(height: 20)
        .craftCapsuleSurface(fill: tint.opacity(palette.isDark ? 0.14 : 0.10), border: tint.opacity(0.28), lineWidth: 0.5)
        .flxFixed(horizontal: true, vertical: true)
        var verdictItems: [AnyView] = [
            capsule,
            flxText(viewModel.formatRuleTestVerdict(result), 11.5, .regular, result.failClosed ? palette.statusAmber : palette.textSecondary)
                .flxLineLimit(2).flxWrap()
        ]
        if viewModel.canQuickCreateRuleForTestResult(result) {
            verdictItems.append(flxSpacer(6))
            verdictItems.append(
                _flxPlainBtn(
                    flxHList(spacing: 4, [
                        flxIcon("plus", 9, .semibold, palette.textSecondary),
                        flxUi(localeStore, "rules.test_create_rule_btn", 11, .medium, palette.textPrimary).flxLineLimit(1)
                    ])
                    .flxPadH(8).flxFrame(height: 22)
                    .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6)
                    .flxShapeRR(6)
                ) {
                    flxTask { _ = await viewModel.createRuleFromTestResult(result) }
                }
                .flxDisabled(viewModel.isMutatingRule)
                .flxFixed(horizontal: true, vertical: true)
            )
        }
        rows.append(flxHL(7, verdictItems).flxPad(.leading, 2))
    } else if let errorText = viewModel.lastRuleTestError, !errorText.isEmpty {
        rows.append(flxHList(spacing: 6, [
            CraftStatusDot(color: palette.statusRed, size: 5.5),
            flxText(errorText, 11.5, .regular, palette.statusRed).flxLineLimit(2)
        ]).flxPad(.leading, 2))
    }
    return flxVL(8, rows)
}
