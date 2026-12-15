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

    var body: some View {
        let inspectedNode = viewModel.inspectedOutboundNode
        let latDisplay = inspectedNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested

        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(localeStore.ui("inspector.node_details"))
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)

                Spacer()

                Button(action: onClose) {
                    Image(systemName: "sidebar.right")
                        .font(.system(size: 13, weight: .regular))
                        .foregroundStyle(isToggleHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .background(
                            isToggleHovered ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .help(localeStore.ui("inspector.toggle_help"))
                .onHover { isToggleHovered = $0 }
            }
            .padding(.top, 14)
            .padding(.horizontal, 14)
            .padding(.bottom, 12)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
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
                        Text(localeStore.ui("nodes.empty_hint"))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary)
                    }
                }
                .padding(14)
            }
            .clipped()
        }
        .frame(width: drawerWidth)
        .frame(maxHeight: .infinity)
        .background(palette.listColumn)
    }

    private func nodeIdentityHeader(node: OutboundNode, latDisplay: NodeLatencyDisplay) -> AnyView {
        AnyView(VStack(alignment: .leading, spacing: 5) {
            Text(node.name)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(2)

            HStack(spacing: 6) {
                CraftProtocolBadge(label: node.protocolShortBadge, palette: palette)
                Text(latencyText(for: latDisplay, localeStore: localeStore))
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(craftLatencyColor(for: latDisplay, palette: palette))
                    .ltrTechnicalField()
            }
        })
    }

    private func nodeTelemetryCard(node: OutboundNode, latDisplay: NodeLatencyDisplay) -> AnyView {
        AnyView(VStack(spacing: 0) {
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
                label: localeStore.ui("inspector.server"),
                value: node.server.isEmpty ? "—" : "\(node.server):\(node.port)",
                monospaced: true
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
        }
        .padding(.horizontal, 12)
        .craftElevatedCard(palette: palette, cornerRadius: 10))
    }

    private func nodeActionButtons(node: OutboundNode) -> AnyView {
        AnyView(VStack(spacing: 6) {
            HStack(spacing: 6) {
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
        })
    }

    private func nodeOverrideSection(for node: OutboundNode) -> AnyView {
        let currentPolicy = viewModel.overridePolicy(for: node.name)
        return AnyView(VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.ui("inspector.override_title"))
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(palette.textSecondary)

            VStack(spacing: 2) {
                ForEach(NodeOverridePolicy.allCases) { policy in
                    let isSelected = currentPolicy == policy
                    let isHovered = hoveredPolicy == policy
                    Button {
                        Task { await viewModel.setNodeOverridePolicy(policy, for: node.name) }
                    } label: {
                        HStack(spacing: 7) {
                            Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                                .font(.system(size: 11.5, weight: .medium))
                                .foregroundStyle(isSelected ? palette.accent : palette.textTertiary)

                            Text(localeStore.ui(policyTitleKey(for: policy)))
                                .font(.system(size: 11.5, weight: isSelected ? .semibold : .regular))
                                .foregroundStyle(isSelected ? palette.textPrimary : palette.textSecondary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)

                            Spacer(minLength: 2)
                        }
                        .padding(.horizontal, 8)
                        .padding(.vertical, 6)
                        .background {
                            if isSelected {
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .fill(palette.rowSelectedFill)
                            } else if isHovered {
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .fill(palette.rowHoverFill)
                            }
                        }
                        .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .help(localeStore.ui(policyHelpKey(for: policy)))
                    .onHover { hovering in
                        hoveredPolicy = hovering ? policy : (hoveredPolicy == policy ? nil : hoveredPolicy)
                    }
                }
            }
            .padding(5)
            .craftElevatedCard(palette: palette, cornerRadius: 10)

            Text(localeStore.ui(policyHelpKey(for: currentPolicy)))
                .font(.system(size: 11))
                .foregroundStyle(palette.textTertiary)
                .fixedSize(horizontal: false, vertical: true)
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

    private var hairlineDivider: some View {
        Rectangle()
            .fill(palette.hairline)
            .frame(height: 0.5)
    }

    private func detailRow(label: String, value: String, monospaced: Bool = false) -> some View {
        HStack(spacing: 8) {
            Text(label)
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary)
                .lineLimit(1)

            Spacer(minLength: 6)

            Text(value)
                .font(monospaced ? .system(size: 11.5, design: .monospaced) : .system(size: 11.5, weight: .medium))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(1)
                .truncationMode(.tail)
                .help(value)
                .ltrTechnicalField()
        }
        .padding(.vertical, 8)
    }
}
