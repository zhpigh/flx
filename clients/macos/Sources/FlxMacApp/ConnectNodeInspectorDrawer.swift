// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import AppKit
import FlxClientCore
import SwiftUI

/// Primary Node Detail & Per-Node Rules Card in the right stage of `ConnectView`.
/// Displays the selected node (or Auto Select's active winner): clean humanized name,
/// honest latency (`—` when untested, never fake green `0 ms`), subscription, protocol,
/// collapsible server details, clear single primary CTA, and integrated Node Rules.
@MainActor @inline(never)
func ConnectNodeDetailCard(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    isRulesExpanded: Binding<Bool>
) -> AnyView {
    let targetNode: OutboundNode? = viewModel.inspectedNodeName.flatMap { explicit in
        viewModel.nodes.first(where: { $0.name == explicit && !$0.isBuiltin })
    } ?? viewModel.effectiveDefaultExitNode ?? viewModel.routableUserNodes.first
    guard let node = targetNode else {
        return flxVL(6, [palette.u(localeStore, _Uk.nodes_empty_hint, _fs(25, 0, 22))]).flxCard(palette, 18, 18)
    }

    let isAutoViewingWinner = viewModel.isAutoSelectOutbound && viewModel.inspectedNodeName == nil
    let isCurrentExit = isAutoViewingWinner || (!viewModel.isAutoSelectOutbound && viewModel.status?.selectedOutbound == node.name)
    let latDisplay = viewModel.latencyDisplay(for: node)
    let cleanName = NodeDisplayFormatter.humanizedNodeLabel(for: node, localeStore: localeStore)
    let groupTitle = node.group.map { NodeDisplayFormatter.humanizedSubscriptionTitle($0, localeStore: localeStore) } ?? localeStore.ui(_Uk.nodes_default_group)

    var titleBadges: [AnyView] = [palette.t(cleanName, _fs(34, 2, 21)).flxTrack(-0.25).flxLineLimit(1, trunc: .tail)]
    if isAutoViewingWinner { titleBadges.append(CraftProtocolBadge(label: localeStore.ui(_Uk.nodes_auto_select_title), palette: palette)) }
    if isCurrentExit {
        titleBadges.append(
            flxH2(4, CraftStatusDot(color: viewModel.isProtectedActive ? palette.statusGreen : palette.textSecondary, size: 5), palette.u(localeStore, _Uk.nodes_current_exit_badge, _fs(21, 1, 22)))
            .flxPadH(7).flxFrame(height: 20).flxBox(palette, 17, 18, 6)
        )
    }

    let headerRow = flxH3(8, flxHL(7, titleBadges), flxSpacer(8), viewModel.isTestingLatency
            ? palette.u(localeStore, _Uk.action_testing, _fs(24, 1, 22, 1))
            : flxH2(8, SignalStrengthBars(display: latDisplay, palette: palette, compact: true), flxNumericText(
                    latencyText(for: latDisplay, localeStore: localeStore), 12.5, .medium, craftLatencyColor(for: latDisplay, palette: palette)
                ).ltrTechnicalField()))

    var actionButtons: [AnyView] = []
    if !isCurrentExit && !node.isBuiltin && !node.isInfoPlaceholder {
        actionButtons.append(palette.upbt(localeStore, _Uk.nodes_set_as_exit, "checkmark", _bf(28, 12, 24, false, false)) { await viewModel.selectNode(node.name) })
    }
    actionButtons.append(palette.bt(localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "inspector.test_node"), viewModel.isTestingLatency ? "hourglass" : "speedometer", _bf(28, 11, 24, false, viewModel.isTestingLatency)) { await viewModel.testLatency(names: [node.name]) })
    if !node.server.isEmpty {
        actionButtons.append(palette.ub(localeStore, _Uk.nodes_copy_link, "doc.on.doc", _bf(28, 11, 24, false, false)) {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString("\(node.protocolName)://\(node.server):\(node.port)", forType: .string)
            viewModel.showToast(localeStore.ui(_Uk.nodes_copied_toast), tone: .info, logToRuntime: false)
        })
    }
    if !node.isBuiltin {
        actionButtons.append(palette.b(V1Copy.t(localeStore, "编辑"), "pencil", _bf(28, 10, 24, false, false)) {
            viewModel.openNodeEditModal(editing: node)
        })
        actionButtons.append(flxSpacer(4))
        actionButtons.append(palette.ubt(localeStore, _Uk.nodes_ctx_delete, "trash", _bf(28, 10, 24, true, false)) { await viewModel.removeNode(name: node.name) })
    }

    let detailRow: (String, AnyView) -> AnyView = { label, valueView in
        flxH3(8, palette.t(label, _fs(24, 0, 22, 1)), flxSpacer(6), valueView).flxPad(.vertical, 10)
    }

    return _flxIntState(0) { st in
        let showAdvancedDetails = (st.wrappedValue & 1) != 0
        let hoveredPolicyIdx = (st.wrappedValue >> 1) - 1
        var detailRows: [AnyView] = [
            palette.div(),
            detailRow(localeStore.ui(_Uk.inspector_group), palette.t(groupTitle, _fs(24, 1, 21, 1)))
        ]
        if !node.server.isEmpty || !node.protocolShortBadge.isEmpty {
            detailRows.append(palette.div())
            detailRows.append(
                _flxPlainBtn(flxSp2(5, palette.u(localeStore, _Uk.settings_advanced, _fs(23, 1, 22)), palette.ic(showAdvancedDetails ? "chevron.up" : "chevron.down", _fs(19, 2, 23))).flxPad(.vertical, 10).flxShapeRect()) {
                    withAnimation(.easeInOut(duration: 0.14)) { _flxSetBit(st, 1, !showAdvancedDetails) }
                }
            )
            if showAdvancedDetails {
                detailRows.append(palette.div())
                detailRows.append(detailRow(localeStore.ui("inspector.protocol"), CraftProtocolBadge(label: node.protocolShortBadge, palette: palette)))
                if !node.server.isEmpty {
                    let host = node.server.hasSuffix(".example") ? "\(node.server.prefix(while: { $0 != "." })).••••" : node.server
                    detailRows.append(palette.div())
                    detailRows.append(detailRow(localeStore.ui(_Uk.inspector_server), palette.n("\(host):\(node.port)", _fs(23, 0, 22)).flxLineLimit(1, trunc: .middle).ltrTechnicalField()))
                }
            }
        }

        if !node.isBuiltin && !node.isInfoPlaceholder {
            let customRuleCount = viewModel.nodePolicy(for: node.name)?.customConditionCount ?? 0
            let hasPolicyOverride = viewModel.overridePolicy(for: node.name) != .followGlobal
            let rulesBadgeCount = customRuleCount + (hasPolicyOverride ? 1 : 0)
            var rulesHdr: [AnyView] = [palette.ic("slider.horizontal.3", _fs(23, 1, 22)), palette.u(localeStore, _Uk.inspector_node_rules_entry, _fs(25, 1, 21))]
            if rulesBadgeCount > 0 {
                rulesHdr.append(palette.n("\(rulesBadgeCount)", _fs(21, 1, 22)).flxPadH(6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill))
            }
            rulesHdr.append(flxSpacer())
            rulesHdr.append(palette.ic(isRulesExpanded.wrappedValue ? "chevron.up" : "chevron.down", _fs(19, 2, 23)))
            detailRows.append(palette.div())
            detailRows.append(_flxPlainBtn(flxHL(7, rulesHdr).flxPad(.vertical, 10).flxShapeRect()) {
                withAnimation(.easeInOut(duration: 0.15)) { isRulesExpanded.wrappedValue.toggle() }
            })
            if isRulesExpanded.wrappedValue {
                detailRows.append(
                    flxV2(12,
                        _nodeOverrideSection(for: node, hoveredIdx: hoveredPolicyIdx, viewModel: viewModel, palette: palette, localeStore: localeStore) { idx in
                            st.wrappedValue = (st.wrappedValue & 1) | ((idx + 1) << 1)
                        },
                        NodePolicyRulesSectionView(nodeName: node.name, viewModel: viewModel, palette: palette, localeStore: localeStore).flxAny()
                    ).flxPad(.top, 4)
                )
            }
        }
        let cardItems: [AnyView] = [headerRow, flxHL(8, actionButtons), flxVL(0, detailRows)]
        return flxVL(12, cardItems).flxPad(20, 18).flxClip().flxCard(palette)
    }
}

@MainActor @inline(never)
private func _nodeOverrideSection(
    for node: OutboundNode, hoveredIdx: Int, viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore, setHover: @escaping (Int) -> Void
) -> AnyView {
    func policyKey(_ policy: NodeOverridePolicy, help: Bool) -> String {
        switch policy {
        case .followGlobal: return help ? "inspector.override_help_follow" : "inspector.override_follow"
        case .forceGlobal: return help ? "inspector.override_help_force_global" : "inspector.override_force_global"
        case .ruleOnly: return help ? "inspector.override_help_rule_only" : "inspector.override_rule_only"
        }
    }
    let currentPolicy = viewModel.overridePolicy(for: node.name)
    let all = Array(NodeOverridePolicy.allCases)
    return flxV3(8, palette.u(localeStore, _Uk.inspector_override_title, _fs(23, 2, 22)), flxVC(2, all.indices.map { i in
            let policy = all[i]
            let isSelected = currentPolicy == policy
            let isHovered = hoveredIdx == i
            return _flxPlainTask(flxH3(7, flxIcon(isSelected ? "checkmark.circle.fill" : "circle", 11.5, .medium, isSelected ? palette.accent : palette.textTertiary), flxText(localeStore.ui(policyKey(policy, help: false)), 12, isSelected ? .semibold : .regular, isSelected ? palette.textPrimary : palette.textSecondary)
                    .flxLineLimit(2).flxTextAlign(.leading), flxSpacer(2)).flxPad(8, 6).craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 6).flxShapeRR(6)) { await viewModel.setNodeOverridePolicy(policy, for: node.name) }.flxHelp(localeStore.ui(policyKey(policy, help: true))).flxHover {
                setHover($0 ? i : (hoveredIdx == i ? -1 : hoveredIdx))
            }
        }).flxPad(5).flxBox(palette, 4, 6, 9), palette.t(localeStore.ui(policyKey(currentPolicy, help: true)), _fs(22, 0, 23)).flxWrap())
}
#endif
