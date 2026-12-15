// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Progressive-disclosure per-node exclusive rules editor inside `ConnectNodeInspectorDrawer`:
/// - Expanded by default when inspecting a concrete node so exclusive rules are immediately reachable
/// - Supports adding/removing `allow_only` (anti-leak allowlist) and `direct_bypass` (direct exception)
/// - Strictly zero exposed trash buttons: item removal is tucked into hover `···` + right-click `.contextMenu`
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

    private var policy: NodePolicyView? {
        viewModel.nodePolicy(for: nodeName)
    }

    private var allowItems: [UserRuleConditionView] {
        policy?.allowOnly ?? []
    }

    private var bypassItems: [UserRuleConditionView] {
        policy?.directBypass ?? []
    }

    private var totalCount: Int {
        allowItems.count + bypassItems.count
    }

    var body: some View {
        DisclosureGroup(isExpanded: $isExpanded) {
            VStack(alignment: .leading, spacing: 12) {
                policyListBlock(
                    title: localeStore.ui("inspector.allow_only_title"),
                    hint: localeStore.ui("inspector.allow_only_hint"),
                    emptyText: localeStore.ui("inspector.allow_only_empty"),
                    items: allowItems,
                    inputText: $allowInput,
                    isApp: $allowIsApp,
                    isAllowOnly: true
                )

                flxDivider(palette.hairline)

                policyListBlock(
                    title: localeStore.ui("inspector.direct_bypass_title"),
                    hint: localeStore.ui("inspector.direct_bypass_hint"),
                    emptyText: localeStore.ui("inspector.direct_bypass_empty"),
                    items: bypassItems,
                    inputText: $bypassInput,
                    isApp: $bypassIsApp,
                    isAllowOnly: false
                )
            }
            .padding(.top, 8)
        } label: {
            HStack(spacing: 6) {
                flxText(localeStore.ui("inspector.node_rules_title"), 11.5, .semibold, palette.textSecondary)

                if totalCount > 0 {
                    flxText(localeStore.ui("inspector.node_rules_count", params: ["count": "\(totalCount)"]), 10, .medium, palette.accent, .monospaced)
                        .padding(.horizontal, 6)
                        .frame(height: 16)
                        .craftCapsuleBg(palette.badgeFill)
                }
                Spacer(minLength: 4)
            }
            .contentShape(Rectangle())
        }
        .padding(10)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    private func policyListBlock(
        title: String,
        hint: String,
        emptyText: String,
        items: [UserRuleConditionView],
        inputText: Binding<String>,
        isApp: Binding<Bool>,
        isAllowOnly: Bool
    ) -> AnyView {
        AnyView(VStack(alignment: .leading, spacing: 6) {
            flxText(title, 11.5, .semibold, palette.textPrimary)

            flxText(hint, 10.5, .regular, palette.textTertiary)
                .fixedSize(horizontal: false, vertical: true)

            if items.isEmpty {
                flxText(emptyText, 11, .regular, palette.textTertiary)
                    .padding(.vertical, 2)
            } else {
                VStack(spacing: 2) {
                    ForEach(Array(items.enumerated()), id: \.offset) { idx, item in
                        conditionRow(
                            item: item,
                            rowKey: "\(isAllowOnly ? "allow" : "bypass")-\(idx)-\(item.id)"
                        ) {
                            Task {
                                _ = await viewModel.removeNodePolicyCondition(
                                    for: nodeName,
                                    at: idx,
                                    fromAllowOnly: isAllowOnly
                                )
                            }
                        }
                    }
                }
            }

            HStack(spacing: 4) {
                Button {
                    isApp.wrappedValue.toggle()
                } label: {
                    Text(
                        localeStore.ui(
                            isApp.wrappedValue ? "inspector.policy_kind_app" : "inspector.policy_kind_target"
                        )
                    )
                    .font(flxFont(10, .medium))
                    .foregroundColor(palette.textSecondary)
                    .padding(.horizontal, 6)
                    .frame(height: 24)
                    .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6)
                }
                .buttonStyle(.plain)

                TextField(
                    localeStore.ui(
                        isApp.wrappedValue ? "inspector.policy_input_app" : "inspector.policy_input_domain"
                    ),
                    text: inputText
                )
                .textFieldStyle(.plain)
                .font(flxFont(11))
                .foregroundColor(palette.textPrimary)
                .padding(.horizontal, 7)
                .frame(height: 24)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 6)
                .onSubmit {
                    submitCondition(inputText: inputText, isApp: isApp.wrappedValue, isAllowOnly: isAllowOnly)
                }

                let canAdd = RuleTargetFormatter.parseNodePolicyCondition(
                    from: inputText.wrappedValue,
                    isApp: isApp.wrappedValue
                ) != nil && !viewModel.isMutatingRule

                Button {
                    submitCondition(inputText: inputText, isApp: isApp.wrappedValue, isAllowOnly: isAllowOnly)
                } label: {
                    flxIcon("plus", 10.5, .semibold, canAdd ? palette.accent : palette.textTertiary)
                        .frame(width: 24, height: 24)
                        .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 6)
                }
                .buttonStyle(.plain)
                .disabled(!canAdd)
                .help(localeStore.ui("inspector.policy_add_btn"))
            }
        })
    }

    private func conditionRow(
        item: UserRuleConditionView,
        rowKey: String,
        onRemove: @escaping () -> Void
    ) -> AnyView {
        let isHovered = hoveredRowKey == rowKey
        let isMenuHovered = hoveredMenuKey == rowKey
        return AnyView(HStack(spacing: 6) {
            flxIcon(symbolName(for: item.conditionType), 10, .medium, palette.textTertiary)
                .frame(width: 14)

            flxText(item.value, 11, .regular, palette.textPrimary, item.conditionType == "app_process" ? .default : .monospaced)
                .lineLimit(1)
                .truncationMode(.tail)
                .help(item.value)
                .ltrTechnicalField()

            Spacer(minLength: 4)

            Menu {
                Button(role: .destructive, action: onRemove) {
                    Label(localeStore.ui("inspector.policy_remove"), systemImage: "trash")
                }
                .disabled(viewModel.isMutatingRule)
            } label: {
                flxIcon("ellipsis", 10.5, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 20, height: 18)
                    .craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 4)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help(localeStore.ui("inspector.policy_actions_help"))
            .opacity(isHovered || isMenuHovered ? 1 : 0)
            .onHover { hovering in
                hoveredMenuKey = hovering ? rowKey : (hoveredMenuKey == rowKey ? nil : hoveredMenuKey)
            }
        }
        .padding(flxEdge(6, 4))
        .craftBg(isHovered ? palette.rowHoverFill : palette.inputFill.opacity(0.6), radius: 6)
        .contentShape(flxRR(6))
        .onHover { hovering in
            hoveredRowKey = hovering ? rowKey : (hoveredRowKey == rowKey ? nil : hoveredRowKey)
        }
        .contextMenu {
            Button(role: .destructive, action: onRemove) {
                Label(localeStore.ui("inspector.policy_remove"), systemImage: "trash")
            }
            .disabled(viewModel.isMutatingRule)
        })
    }

    private func submitCondition(
        inputText: Binding<String>,
        isApp: Bool,
        isAllowOnly: Bool
    ) {
        guard let condition = RuleTargetFormatter.parseNodePolicyCondition(
            from: inputText.wrappedValue,
            isApp: isApp
        ) else {
            return
        }
        inputText.wrappedValue = ""
        Task {
            _ = await viewModel.addNodePolicyCondition(
                for: nodeName,
                condition: condition,
                toAllowOnly: isAllowOnly
            )
        }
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
