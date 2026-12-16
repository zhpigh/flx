// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Right Node Details drawer for `ConnectView` — dedicated strictly to the selected/inspected node:
/// - Node identity, protocol, group, server, latency, active connections
/// - Per-node actions: Test Node & Delete Node
/// - Persisted per-node override selector (`Follow Global` / `Force Global When Selected` / `Rules Exit Only`)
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
        flxErase {
        let inspectedNode = viewModel.inspectedOutboundNode
        let latDisplay = inspectedNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested

        FlxVStack(alignment: .leading, spacing: 0) {
            FlxHStack {
                flxText(localeStore.ui("inspector.node_details"), 12.5, .semibold, palette.textPrimary)

                Spacer()

                FlxBtn(action: onClose) {
                    flxIcon("sidebar.right", 13, .regular, isToggleHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 26, height: 26)
                        .craftBg(isToggleHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .flxHelp(localeStore.ui("inspector.toggle_help"))
                .flxHover { isToggleHovered = $0 }
            }
            .flxPad(.top, 14)
            .flxPad(.horizontal, 14)
            .flxPad(.bottom, 12)

            flxDivider(palette.hairline)

            FlxScroll(.vertical, showsIndicators: false) {
                FlxVStack(alignment: .leading, spacing: 14) {
                    if let node = inspectedNode {
                        nodeIdentityHeader(node: node, latDisplay: latDisplay)
                        nodeTelemetryCard(node: node, latDisplay: latDisplay)
                        nodeActionButtons(node: node)

                        if !node.isBuiltin && !node.isInfoPlaceholder {
                            nodeOverrideSection(for: node)
                            NodePolicyRulesSectionView(
                                nodeName: node.name,
                                viewModel: viewModel,
                                palette: palette,
                                localeStore: localeStore
                            )
                        }
                    } else {
                        flxText(localeStore.ui("nodes.empty_hint"), 12, .regular, palette.textSecondary)
                    }
                }
                .flxPad(14)
            }
            .flxClip()
        }
        .flxFrame(width: drawerWidth)
        .flxFlexFrame(maxHeight: .infinity)
        .flxFillBg(palette.listColumn)
    }
    }

    private func nodeIdentityHeader(node: OutboundNode, latDisplay: NodeLatencyDisplay) -> AnyView {
        FlxVStack(alignment: .leading, spacing: 5) {
            flxText(node.name, 14, .semibold, palette.textPrimary)
                .flxLineLimit(2)

            FlxHStack(spacing: 6) {
                CraftProtocolBadge(label: node.protocolShortBadge, palette: palette)
                flxText(latencyText(for: latDisplay, localeStore: localeStore), 11.5, .regular, craftLatencyColor(for: latDisplay, palette: palette), .monospaced)
                    .ltrTechnicalField()
            }
        }
    }

    private func nodeTelemetryCard(node: OutboundNode, latDisplay: NodeLatencyDisplay) -> AnyView {
        FlxVStack(spacing: 0) {
            detailRow(
                label: localeStore.ui("inspector.protocol"),
                value: node.protocolShortBadge,
                monospaced: true
            )
            hairlineDivider
            detailRow(
                label: localeStore.ui("inspector.group"),
                value: node.group ?? localeStore.ui("nodes.default_group")
            )
            hairlineDivider
            detailRow(
                label: localeStore.ui("inspector.latency"),
                value: latencyText(for: latDisplay, localeStore: localeStore),
                monospaced: true
            )
            hairlineDivider
            detailRow(
                label: localeStore.ui("inspector.active_conns"),
                value: "\(viewModel.trafficStats.activeConnections)",
                monospaced: true
            )
            if !node.server.isEmpty {
                advancedDetailsRow(for: node)
            }
        }
        .flxPad(.horizontal, 12)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }

    @inline(never)
    private func advancedDetailsRow(for node: OutboundNode) -> AnyView {
        FlxVStack(alignment: .leading, spacing: 0) {
            hairlineDivider
            FlxBtn {
                showAdvancedDetails.toggle()
            } label: {
                FlxHStack(spacing: 4) {
                    flxText(localeStore.ui("settings.advanced"), 11, .medium, palette.textTertiary)
                    flxIcon(showAdvancedDetails ? "chevron.up" : "chevron.down", 9.5, .regular, palette.textTertiary)
                }
                .flxPad(.vertical, 7)
                .flxShapeRect()
            }
            if showAdvancedDetails {
                hairlineDivider
                detailRow(label: localeStore.ui("inspector.server"), value: "\(Self.desensitizedHost(node.server)):\(node.port)", monospaced: true)
            }
        }
    }

    private func nodeActionButtons(node: OutboundNode) -> AnyView {
        FlxVStack(spacing: 6) {
            FlxHStack(spacing: 6) {
                CraftBorderedButton(
                    title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "inspector.test_node"),
                    systemImage: "speedometer",
                    height: 28,
                    horizontalPadding: 9,
                    palette: palette,
                    disabled: viewModel.isTestingLatency
                ) {
                    Task { await viewModel.testLatency(names: [node.name]) }
                }

                if !node.isBuiltin {
                    CraftBorderedButton(
                        title: localeStore.ui("nodes.ctx_delete"),
                        systemImage: "trash",
                        destructive: true,
                        height: 28,
                        horizontalPadding: 9,
                        palette: palette
                    ) {
                        Task { await viewModel.removeNode(name: node.name) }
                    }
                }
            }
        }
    }

    private func nodeOverrideSection(for node: OutboundNode) -> AnyView {
        let currentPolicy = viewModel.overridePolicy(for: node.name)
        return AnyView(VStack(alignment: .leading, spacing: 8) {
            flxText(localeStore.ui("inspector.override_title"), 11.5, .semibold, palette.textSecondary)

            flxVList(spacing: 2, NodeOverridePolicy.allCases.map { policy in
                let isSelected = currentPolicy == policy
                let isHovered = hoveredPolicy == policy
                return FlxBtn {
                    Task { await viewModel.setNodeOverridePolicy(policy, for: node.name) }
                } label: {
                    FlxHStack(spacing: 7) {
                        flxIcon(isSelected ? "checkmark.circle.fill" : "circle", 11.5, .medium, isSelected ? palette.accent : palette.textTertiary)

                        flxText(localeStore.ui(policyTitleKey(for: policy)), 11.5, isSelected ? .semibold : .regular, isSelected ? palette.textPrimary : palette.textSecondary)
                            .flxLineLimit(2)
                            .flxTextAlign(.leading)

                        Spacer(minLength: 2)
                    }
                    .flxPad(flxEdge(8, 6))
                    .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 6)
                    .flxShapeRR(6)
                }
                .flxHelp(localeStore.ui(policyHelpKey(for: policy)))
                .flxHover { hovering in
                    hoveredPolicy = hovering ? policy : (hoveredPolicy == policy ? nil : hoveredPolicy)
                }
            })
            .flxPad(5)
            .craftElevatedCard(palette: palette, cornerRadius: 10)

            flxText(localeStore.ui(policyHelpKey(for: currentPolicy)), 11, .regular, palette.textTertiary)
                .flxFixed(horizontal: false, vertical: true)
        })
    }

    private func policyTitleKey(for policy: NodeOverridePolicy) -> String {
        switch policy {
        case .followGlobal: return "inspector.override_follow"
        case .forceGlobal: return "inspector.override_force_global"
        case .ruleOnly: return "inspector.override_rule_only"
        }
    }

    private func policyHelpKey(for policy: NodeOverridePolicy) -> String {
        switch policy {
        case .followGlobal: return "inspector.override_help_follow"
        case .forceGlobal: return "inspector.override_help_force_global"
        case .ruleOnly: return "inspector.override_help_rule_only"
        }
    }

    private var hairlineDivider: AnyView {
        flxDivider(palette.hairline)
    }

    @inline(never)
    private static func desensitizedHost(_ raw: String) -> String {
        guard !raw.isEmpty else { return "—" }
        return raw.hasSuffix(".example") ? "\(raw.prefix(while: { $0 != "." })).••••" : raw
    }

    private func detailRow(label: String, value: String, monospaced: Bool = false) -> AnyView {
        FlxHStack(spacing: 8) {
            flxText(label, 11.5, .regular, palette.textSecondary)
                .flxLineLimit(1)

            Spacer(minLength: 6)

            flxText(value, 11.5, monospaced ? .regular : .medium, palette.textPrimary, monospaced ? .monospaced : .default)
                .flxLineLimit(1, trunc: monospaced ? .middle : .tail)
                .flxHelp(value)
                .ltrTechnicalField()
        }
        .flxPad(.vertical, 8)
    }
}
