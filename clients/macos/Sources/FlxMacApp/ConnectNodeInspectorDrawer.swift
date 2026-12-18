// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Primary Node Detail & Per-Node Rules Card in the right stage of `ConnectView`.
/// Displays the selected node (or Auto Select's active winner): clean humanized name,
/// honest latency (`—` when untested, never fake green `0 ms`), subscription, protocol,
/// collapsible server details, clear single primary CTA, and integrated Node Rules.
struct ConnectNodeDetailCard: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    @Binding var isRulesExpanded: Bool

    @State private var hoveredPolicy: NodeOverridePolicy?
    @State private var showAdvancedDetails: Bool = false

    private var targetNode: OutboundNode? {
        if let explicit = viewModel.inspectedNodeName,
           let matched = viewModel.nodes.first(where: { $0.name == explicit && !$0.isBuiltin }) {
            return matched
        }
        return viewModel.effectiveDefaultExitNode ?? viewModel.routableUserNodes.first
    }

    var body: AnyView {
        guard let node = targetNode else {
            return flxVList(alignment: .leading, spacing: 6, [
                flxText(localeStore.ui("nodes.empty_hint"), 12.5, .regular, palette.textSecondary)
            ]).flxPad(18).craftElevatedCard(palette: palette, cornerRadius: 12)
        }

        let isAutoViewingWinner = viewModel.isAutoSelectOutbound && viewModel.inspectedNodeName == nil
        let isCurrentExit = isAutoViewingWinner || (!viewModel.isAutoSelectOutbound && viewModel.status?.selectedOutbound == node.name)
        let latDisplay = viewModel.latencyDisplay(for: node)
        let cleanName = NodeDisplayFormatter.humanizedNodeLabel(for: node, localeStore: localeStore)
        let groupTitle = node.group.map {
            NodeDisplayFormatter.humanizedSubscriptionTitle($0, localeStore: localeStore)
        } ?? localeStore.ui("nodes.default_group")

        var titleBadges: [AnyView] = [
            flxText(cleanName, 17, .semibold, palette.textPrimary).flxTrack(-0.25).flxLineLimit(1, trunc: .tail)
        ]
        if isAutoViewingWinner {
            titleBadges.append(CraftProtocolBadge(label: localeStore.ui("nodes.auto_select_title"), palette: palette))
        }
        if isCurrentExit {
            titleBadges.append(
                flxHList(spacing: 4, [
                    CraftStatusDot(color: viewModel.isProtectedActive ? palette.statusGreen : palette.textSecondary, size: 5),
                    flxText(localeStore.ui("nodes.current_exit_badge"), 10.5, .medium, palette.textSecondary)
                ])
                .flxPad(.horizontal, 7).flxFrame(height: 20)
                .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
            )
        }

        let headerRow = flxHList(alignment: .center, spacing: 8, [
            flxHList(alignment: .center, spacing: 7, titleBadges),
            flxSpacer(8),
            viewModel.isTestingLatency
                ? flxText(localeStore.ui("action.testing"), 12, .medium, palette.textSecondary).flxLineLimit(1)
                : flxHList(alignment: .center, spacing: 8, [
                    SignalStrengthBars(display: latDisplay, palette: palette, compact: true),
                    flxNumericText(
                        latencyText(for: latDisplay, localeStore: localeStore),
                        12.5, .medium,
                        craftLatencyColor(for: latDisplay, palette: palette)
                    ).ltrTechnicalField()
                ])
        ])

        var actionButtons: [AnyView] = []
        if !isCurrentExit && !node.isBuiltin && !node.isInfoPlaceholder {
            actionButtons.append(
                CraftPrimaryButton(
                    title: localeStore.ui("nodes.set_as_exit"),
                    systemImage: "checkmark",
                    height: 28,
                    horizontalPadding: 12,
                    fontSize: 12,
                    palette: palette
                ) {
                    flxTask { await viewModel.selectNode(node.name) }
                }
            )
        }
        actionButtons.append(
            CraftBorderedButton(
                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "inspector.test_node"),
                systemImage: viewModel.isTestingLatency ? "hourglass" : "speedometer",
                height: 28,
                horizontalPadding: 11,
                palette: palette,
                disabled: viewModel.isTestingLatency
            ) {
                flxTask { await viewModel.testLatency(names: [node.name]) }
            }
        )
        if !node.server.isEmpty {
            actionButtons.append(
                CraftBorderedButton(
                    title: localeStore.ui("nodes.copy_link"),
                    systemImage: "doc.on.doc",
                    height: 28,
                    horizontalPadding: 11,
                    palette: palette
                ) {
                    copyNodeAddress(node)
                }
            )
        }
        if !node.isBuiltin {
            actionButtons.append(flxSpacer(4))
            actionButtons.append(
                CraftBorderedButton(
                    title: localeStore.ui("nodes.ctx_delete"),
                    systemImage: "trash",
                    destructive: true,
                    height: 28,
                    horizontalPadding: 10,
                    palette: palette
                ) {
                    flxTask { await viewModel.removeNode(name: node.name) }
                }
            )
        }

        var detailRows: [AnyView] = [
            detailRow(label: localeStore.ui("inspector.group"), valueView: flxText(groupTitle, 12, .medium, palette.textPrimary).flxLineLimit(1))
        ]
        if !node.server.isEmpty || !node.protocolShortBadge.isEmpty {
            detailRows.append(flxDivider(palette.hairline))
            detailRows.append(
                _flxPlainBtn(flxHList(spacing: 5, [
                    flxText(localeStore.ui("settings.advanced"), 11.5, .medium, palette.textSecondary),
                    flxSpacer(),
                    flxIcon(showAdvancedDetails ? "chevron.up" : "chevron.down", 9.5, .semibold, palette.textTertiary)
                ]).flxPad(.vertical, 8).flxShapeRect()) {
                    withAnimation(.easeInOut(duration: 0.14)) { showAdvancedDetails.toggle() }
                }
            )
            if showAdvancedDetails {
                detailRows.append(flxDivider(palette.hairline))
                detailRows.append(
                    detailRow(label: localeStore.ui("inspector.protocol"), valueView: CraftProtocolBadge(label: node.protocolShortBadge, palette: palette))
                )
                if !node.server.isEmpty {
                    detailRows.append(flxDivider(palette.hairline))
                    detailRows.append(
                        detailRow(
                            label: localeStore.ui("inspector.server"),
                            valueView: flxNumericText("\(Self.desensitizedHost(node.server)):\(node.port)", 11.5, .regular, palette.textSecondary)
                                .flxLineLimit(1, trunc: .middle).ltrTechnicalField()
                        )
                    )
                }
            }
        }

        var cardItems: [AnyView] = [
            headerRow,
            flxHList(alignment: .center, spacing: 8, actionButtons),
            flxDivider(palette.hairline),
            flxVList(alignment: .leading, spacing: 0, detailRows)
        ]

        if !node.isBuiltin && !node.isInfoPlaceholder {
            let customRuleCount = viewModel.nodePolicy(for: node.name)?.customConditionCount ?? 0
            let hasPolicyOverride = viewModel.overridePolicy(for: node.name) != .followGlobal
            let rulesBadgeCount = customRuleCount + (hasPolicyOverride ? 1 : 0)
            var rulesHdr: [AnyView] = [
                flxIcon("slider.horizontal.3", 11.5, .medium, palette.textSecondary),
                flxText(localeStore.ui("inspector.node_rules_entry"), 12.5, .medium, palette.textPrimary)
            ]
            if rulesBadgeCount > 0 {
                rulesHdr.append(
                    flxNumericText("\(rulesBadgeCount)", 10.5, .medium, palette.textSecondary)
                        .flxPad(.horizontal, 6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill)
                )
            }
            rulesHdr.append(flxSpacer())
            rulesHdr.append(flxIcon(isRulesExpanded ? "chevron.up" : "chevron.down", 9.5, .semibold, palette.textTertiary))

            cardItems.append(flxDivider(palette.hairline))
            cardItems.append(
                _flxPlainBtn(flxHList(alignment: .center, spacing: 7, rulesHdr).flxPad(.vertical, 2).flxShapeRect()) {
                    withAnimation(.easeInOut(duration: 0.15)) { isRulesExpanded.toggle() }
                }
            )
            if isRulesExpanded {
                cardItems.append(nodeOverrideSection(for: node))
                cardItems.append(
                    NodePolicyRulesSectionView(
                        nodeName: node.name,
                        viewModel: viewModel,
                        palette: palette,
                        localeStore: localeStore
                    ).flxAny()
                )
            }
        }

        return flxVList(alignment: .leading, spacing: 12, cardItems)
            .flxPad(flxEdge(20, 18)).flxClip().craftElevatedCard(palette: palette, cornerRadius: 12)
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
                    flxText(localeStore.ui(policyKey(policy, help: false)), 12, isSelected ? .semibold : .regular, isSelected ? palette.textPrimary : palette.textSecondary)
                        .flxLineLimit(2).flxTextAlign(.leading),
                    flxSpacer(2)
                ]).flxPad(flxEdge(8, 6)).craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 6).flxShapeRR(6)) {
                    flxTask { await viewModel.setNodeOverridePolicy(policy, for: node.name) }
                }.flxHelp(localeStore.ui(policyKey(policy, help: true))).flxHover {
                    hoveredPolicy = $0 ? policy : (hoveredPolicy == policy ? nil : hoveredPolicy)
                }
            }).flxPad(5).craftBoxSurface(fill: palette.cardSecondary, border: palette.hairline, radius: 9, lineWidth: 0.5),
            flxText(localeStore.ui(policyKey(currentPolicy, help: true)), 11, .regular, palette.textTertiary)
                .flxFixed(horizontal: false, vertical: true)
        ])
    }

    private func policyKey(_ policy: NodeOverridePolicy, help: Bool) -> String {
        switch policy {
        case .followGlobal: return help ? "inspector.override_help_follow" : "inspector.override_follow"
        case .forceGlobal: return help ? "inspector.override_help_force_global" : "inspector.override_force_global"
        case .ruleOnly: return help ? "inspector.override_help_rule_only" : "inspector.override_rule_only"
        }
    }

    private func copyNodeAddress(_ node: OutboundNode) {
        let addr = "\(node.protocolName)://\(node.server):\(node.port)"
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(addr, forType: .string)
        viewModel.showToast(localeStore.ui("nodes.copied_toast"), tone: .info, logToRuntime: false)
    }

    @inline(never)
    private static func desensitizedHost(_ raw: String) -> String {
        guard !raw.isEmpty else { return "—" }
        return raw.hasSuffix(".example") ? "\(raw.prefix(while: { $0 != "." })).••••" : raw
    }

    @inline(never)
    private func detailRow(label: String, valueView: AnyView) -> AnyView {
        flxHList(alignment: .center, spacing: 8, [
            flxText(label, 12, .regular, palette.textSecondary).flxLineLimit(1),
            flxSpacer(6),
            valueView
        ]).flxPad(.vertical, 8)
    }
}
