// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Progressive-disclosure per-node exclusive rules editor inside `ConnectNodeInspectorDrawer`.
struct NodePolicyRulesSectionView: View {
    let nodeName: String
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isExpanded: Bool = true
    @State private var allowInput: String = ""
    @State private var allowIsApp: Bool = false
    @State private var bypassInput: String = ""
    @State private var bypassIsApp: Bool = false
    @State private var hoveredRowKey: String?
    @State private var hoveredMenuKey: String?

    private var policy: NodePolicyView? { viewModel.nodePolicy(for: nodeName) }
    private var allowItems: [UserRuleConditionView] { policy?.allowOnly ?? [] }
    private var bypassItems: [UserRuleConditionView] { policy?.directBypass ?? [] }

    var body: AnyView {
        let totalCount = allowItems.count + bypassItems.count
        var hdr: [AnyView] = [
            flxIcon(isExpanded ? "chevron.down" : "chevron.right", 9.5, .medium, palette.textSecondary),
            flxText(localeStore.ui("inspector.node_rules_title"), 11.5, .semibold, palette.textSecondary)
        ]
        if totalCount > 0 {
            hdr.append(flxText(localeStore.ui("inspector.node_rules_count", params: ["count": "\(totalCount)"]), 10, .medium, palette.accent, .monospaced)
                .flxPad(.horizontal, 6).flxFrame(height: 16).craftCapsuleBg(palette.badgeFill))
        }
        hdr.append(flxSpacer(4))
        var cardItems: [AnyView] = [_flxPlainBtn(flxHList(spacing: 6, hdr).flxShapeRect()) { isExpanded.toggle() }]
        if isExpanded {
            cardItems.append(flxVList(alignment: .leading, spacing: 12, [
                policyListBlock(title: localeStore.ui("inspector.allow_only_title"), hint: localeStore.ui("inspector.allow_only_hint"), emptyText: localeStore.ui("inspector.allow_only_empty"), items: allowItems, inputText: $allowInput, isApp: $allowIsApp, isAllowOnly: true),
                flxDivider(palette.hairline),
                policyListBlock(title: localeStore.ui("inspector.direct_bypass_title"), hint: localeStore.ui("inspector.direct_bypass_hint"), emptyText: localeStore.ui("inspector.direct_bypass_empty"), items: bypassItems, inputText: $bypassInput, isApp: $bypassIsApp, isAllowOnly: false)
            ]).flxPad(.top, 8))
        }
        return flxVList(alignment: .leading, spacing: 0, cardItems).flxPad(10).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    @inline(never)
    private func policyListBlock(title: String, hint: String, emptyText: String, items: [UserRuleConditionView], inputText: Binding<String>, isApp: Binding<Bool>, isAllowOnly: Bool) -> AnyView {
        let canAdd = RuleTargetFormatter.parseNodePolicyCondition(from: inputText.wrappedValue, isApp: isApp.wrappedValue) != nil && !viewModel.isMutatingRule
        let listPart: AnyView = items.isEmpty
            ? flxText(emptyText, 11, .regular, palette.textTertiary).flxPad(.vertical, 2)
            : flxVList(spacing: 2, items.enumerated().map { idx, item in
                conditionRow(item: item, rowKey: "\(isAllowOnly ? "allow" : "bypass")-\(idx)-\(item.id)") {
                    flxTask { _ = await viewModel.removeNodePolicyCondition(for: nodeName, at: idx, fromAllowOnly: isAllowOnly) }
                }
            })
        return flxVList(alignment: .leading, spacing: 6, [
            flxText(title, 11.5, .semibold, palette.textPrimary),
            flxText(hint, 10.5, .regular, palette.textTertiary).flxFixed(horizontal: false, vertical: true),
            listPart,
            flxHList(spacing: 4, [
                _flxPlainBtn(flxText(localeStore.ui(isApp.wrappedValue ? "inspector.policy_kind_app" : "inspector.policy_kind_target"), 10, .medium, palette.textSecondary)
                    .flxPad(.horizontal, 6).flxFrame(height: 24).craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6)) { isApp.wrappedValue.toggle() },
                AnyView(TextField(localeStore.ui(isApp.wrappedValue ? "inspector.policy_input_app" : "inspector.policy_input_domain"), text: inputText)
                    .flxPlainTextField().flxSetFont(flxFont(11)).flxFg(palette.textPrimary)
                    .flxPad(.horizontal, 7).flxFrame(height: 24).craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 6)
                    .onSubmit { submitCondition(inputText: inputText, isApp: isApp.wrappedValue, isAllowOnly: isAllowOnly) }),
                _flxPlainBtn(flxIcon("plus", 10.5, .semibold, canAdd ? palette.accent : palette.textTertiary)
                    .flxFrame(width: 24, height: 24).craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 6)) {
                    submitCondition(inputText: inputText, isApp: isApp.wrappedValue, isAllowOnly: isAllowOnly)
                }.flxDisabled(!canAdd).flxHelp(localeStore.ui("inspector.policy_add_btn"))
            ])
        ])
    }

    @inline(never)
    private func conditionRow(item: UserRuleConditionView, rowKey: String, onRemove: @escaping () -> Void) -> AnyView {
        let isHovered = hoveredRowKey == rowKey
        let isMenuHovered = hoveredMenuKey == rowKey
        return flxHList(spacing: 6, [
            flxIcon(symbolName(for: item.conditionType), 10, .medium, palette.textTertiary).flxFrame(width: 14),
            flxText(item.value, 11, .regular, palette.textPrimary, item.conditionType == "app_process" ? .default : .monospaced)
                .flxLineLimit(1, trunc: .middle).flxHelp(item.value).ltrTechnicalField(),
            flxSpacer(4),
            Menu {
                Button(role: .destructive, action: onRemove) { Label(localeStore.ui("inspector.policy_remove"), systemImage: "trash") }.flxDisabled(viewModel.isMutatingRule)
            } label: {
                flxIcon("ellipsis", 10.5, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 20, height: 18).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 4)
            }
            .flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true)
            .flxHelp(localeStore.ui("inspector.policy_actions_help"))
            .flxOpacity(isHovered || isMenuHovered ? 1 : 0)
            .flxHover { hoveredMenuKey = $0 ? rowKey : (hoveredMenuKey == rowKey ? nil : hoveredMenuKey) }
        ])
        .flxPad(flxEdge(6, 4)).craftBg(isHovered ? palette.rowHoverFill : palette.inputFill.opacity(0.6), radius: 6).flxShapeRR(6)
        .flxHover { hoveredRowKey = $0 ? rowKey : (hoveredRowKey == rowKey ? nil : hoveredRowKey) }
        .contextMenu { Button(role: .destructive, action: onRemove) { Label(localeStore.ui("inspector.policy_remove"), systemImage: "trash") }.flxDisabled(viewModel.isMutatingRule) }
        .flxAny()
    }

    private func submitCondition(inputText: Binding<String>, isApp: Bool, isAllowOnly: Bool) {
        guard let condition = RuleTargetFormatter.parseNodePolicyCondition(from: inputText.wrappedValue, isApp: isApp) else { return }
        inputText.wrappedValue = ""
        flxTask { _ = await viewModel.addNodePolicyCondition(for: nodeName, condition: condition, toAllowOnly: isAllowOnly) }
    }

    private func symbolName(for conditionType: String) -> String {
        switch conditionType.lowercased() {
        case "app_process": return "app"
        case "api_endpoint": return "point.3.connected.trianglepath.dotted"
        case "process_and_target": return "app.badge"
        case "ip_cidr": return "network"
        case "service_pack": return "square.stack.3d.up"
        default: return "globe"
        }
    }
}
