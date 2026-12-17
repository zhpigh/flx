// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Right Node Details drawer for `ConnectView`.
struct ConnectNodeInspectorDrawer: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    var drawerWidth: CGFloat = 224
    let onClose: () -> Void

    @State private var isToggleHovered: Bool = false
    @State private var hoveredPolicy: NodeOverridePolicy?
    @State private var showAdvancedDetails: Bool = false

    var body: AnyView {
        let inspectedNode = viewModel.inspectedOutboundNode
        let latDisplay = inspectedNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested
        var bodyItems: [AnyView] = []
        if let node = inspectedNode {
            bodyItems.append(flxVList(alignment: .leading, spacing: 5, [
                flxText(node.name, 14, .semibold, palette.textPrimary).flxLineLimit(2),
                flxHList(spacing: 6, [
                    CraftProtocolBadge(label: node.protocolShortBadge, palette: palette),
                    flxText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette), .monospaced).ltrTechnicalField()
                ])
            ]))
            bodyItems.append(nodeTelemetryCard(node: node, latDisplay: latDisplay))
            var actBtns: [AnyView] = [
                CraftBorderedButton(title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "inspector.test_node"), systemImage: "speedometer", height: 28, horizontalPadding: 9, palette: palette, disabled: viewModel.isTestingLatency) {
                    flxTask { await viewModel.testLatency(names: [node.name]) }
                }
            ]
            if !node.isBuiltin {
                actBtns.append(CraftBorderedButton(title: localeStore.ui("nodes.ctx_delete"), systemImage: "trash", destructive: true, height: 28, horizontalPadding: 9, palette: palette) {
                    flxTask { await viewModel.removeNode(name: node.name) }
                })
            }
            bodyItems.append(flxHList(spacing: 6, actBtns))
            if !node.isBuiltin && !node.isInfoPlaceholder {
                bodyItems.append(nodeOverrideSection(for: node))
                bodyItems.append(NodePolicyRulesSectionView(nodeName: node.name, viewModel: viewModel, palette: palette, localeStore: localeStore).flxAny())
            }
        } else {
            bodyItems.append(flxText(localeStore.ui("nodes.empty_hint"), 12, .regular, palette.textSecondary))
        }

        return flxVList(alignment: .leading, spacing: 0, [
            flxHList(spacing: 8, [
                flxText(localeStore.ui("inspector.node_details"), 12.5, .semibold, palette.textPrimary), flxSpacer(),
                _flxPlainBtn(flxIcon("sidebar.right", 13, .regular, isToggleHovered ? palette.textPrimary : palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(isToggleHovered ? palette.rowHoverFill : .clear, radius: 6), action: onClose)
                    .flxHelp(localeStore.ui("inspector.toggle_help")).flxHover { isToggleHovered = $0 }
            ]).flxPad(.top, 14).flxPad(.horizontal, 14).flxPad(.bottom, 12),
            flxDivider(palette.hairline),
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 14, bodyItems).flxPad(14)).flxClip()
        ]).flxFrame(width: drawerWidth).flxFlexFrame(maxHeight: .infinity).flxFillBg(palette.listColumn)
    }

    @inline(never)
    private func nodeTelemetryCard(node: OutboundNode, latDisplay: NodeLatencyDisplay) -> AnyView {
        var rows: [AnyView] = [
            detailRow(label: localeStore.ui("inspector.protocol"), value: node.protocolShortBadge, monospaced: true),
            flxDivider(palette.hairline),
            detailRow(label: localeStore.ui("inspector.group"), value: node.group ?? localeStore.ui("nodes.default_group")),
            flxDivider(palette.hairline),
            detailRow(label: localeStore.ui("inspector.latency"), value: latencyText(for: latDisplay, localeStore: localeStore), monospaced: true),
            flxDivider(palette.hairline),
            detailRow(label: localeStore.ui("inspector.active_conns"), value: "\(viewModel.trafficStats.activeConnections)", monospaced: true)
        ]
        if !node.server.isEmpty {
            rows.append(flxDivider(palette.hairline))
            rows.append(_flxPlainBtn(flxHList(spacing: 4, [
                flxText(localeStore.ui("settings.advanced"), 11, .medium, palette.textTertiary),
                flxIcon(showAdvancedDetails ? "chevron.up" : "chevron.down", 9.5, .regular, palette.textTertiary)
            ]).flxPad(.vertical, 7).flxShapeRect()) { showAdvancedDetails.toggle() })
            if showAdvancedDetails {
                rows.append(flxDivider(palette.hairline))
                rows.append(detailRow(label: localeStore.ui("inspector.server"), value: "\(Self.desensitizedHost(node.server)):\(node.port)", monospaced: true))
            }
        }
        return flxVList(alignment: .leading, spacing: 0, rows).flxPad(.horizontal, 12).craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    @inline(never)
    private func nodeOverrideSection(for node: OutboundNode) -> AnyView {
        let currentPolicy = viewModel.overridePolicy(for: node.name)
        return flxVList(alignment: .leading, spacing: 8, [
            flxText(localeStore.ui("inspector.override_title"), 11.5, .semibold, palette.textSecondary),
            flxVList(spacing: 2, NodeOverridePolicy.allCases.map { policy in
                let isSelected = currentPolicy == policy
                let isHovered = hoveredPolicy == policy
                return _flxPlainBtn(flxHList(spacing: 7, [
                    flxIcon(isSelected ? "checkmark.circle.fill" : "circle", 11.5, .medium, isSelected ? palette.accent : palette.textTertiary),
                    flxText(localeStore.ui(policyKey(policy, help: false)), 11.5, isSelected ? .semibold : .regular, isSelected ? palette.textPrimary : palette.textSecondary).flxLineLimit(2).flxTextAlign(.leading),
                    flxSpacer(2)
                ]).flxPad(flxEdge(8, 6)).craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 6).flxShapeRR(6)) {
                    flxTask { await viewModel.setNodeOverridePolicy(policy, for: node.name) }
                }.flxHelp(localeStore.ui(policyKey(policy, help: true))).flxHover { hoveredPolicy = $0 ? policy : (hoveredPolicy == policy ? nil : hoveredPolicy) }
            }).flxPad(5).craftElevatedCard(palette: palette, cornerRadius: 10),
            flxText(localeStore.ui(policyKey(currentPolicy, help: true)), 11, .regular, palette.textTertiary).flxFixed(horizontal: false, vertical: true)
        ])
    }

    private func policyKey(_ policy: NodeOverridePolicy, help: Bool) -> String {
        switch policy {
        case .followGlobal: return help ? "inspector.override_help_follow" : "inspector.override_follow"
        case .forceGlobal: return help ? "inspector.override_help_force_global" : "inspector.override_force_global"
        case .ruleOnly: return help ? "inspector.override_help_rule_only" : "inspector.override_rule_only"
        }
    }

    @inline(never)
    private static func desensitizedHost(_ raw: String) -> String {
        guard !raw.isEmpty else { return "—" }
        return raw.hasSuffix(".example") ? "\(raw.prefix(while: { $0 != "." })).••••" : raw
    }

    @inline(never)
    private func detailRow(label: String, value: String, monospaced: Bool = false) -> AnyView {
        flxHList(spacing: 8, [
            flxText(label, 11.5, .regular, palette.textSecondary).flxLineLimit(1),
            flxSpacer(6),
            flxText(value, 11.5, monospaced ? .regular : .medium, palette.textPrimary, monospaced ? .monospaced : .default)
                .flxLineLimit(1, trunc: monospaced ? .middle : .tail).flxHelp(value).ltrTechnicalField()
        ]).flxPad(.vertical, 8)
    }
}
