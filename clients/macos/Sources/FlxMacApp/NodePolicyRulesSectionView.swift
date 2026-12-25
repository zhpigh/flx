// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Progressive-disclosure per-node exclusive rules editor inside `ConnectNodeInspectorDrawer`.
@MainActor @inline(never)
func NodePolicyRulesSectionView(
    nodeName: String,
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let policy = viewModel.nodePolicy(for: nodeName)
    let allowItems = policy?.allowOnly ?? []
    let bypassItems = policy?.directBypass ?? []
    let totalCount = allowItems.count + bypassItems.count

    func symbolName(_ ct: String) -> String {
        switch _flxLow(ct) {
        case "app_process": return "app"
        case "api_endpoint": return "point.3.connected.trianglepath.dotted"
        case "process_and_target": return "app.badge"
        case "ip_cidr": return "network"
        case "service_pack": return "square.stack.3d.up"
        default: return "globe"
        }
    }

    return _flxBagState(_FlxBag(i: 1)) { bag in
        let isExpanded = (bag.wrappedValue.i & 1) != 0
        var hdr: [AnyView] = [
            palette.ic(isExpanded ? "chevron.down" : "chevron.right", _fs(19, 1, 22)),
            palette.u(localeStore, _Uk.inspector_node_rules_title, _fs(23, 2, 22))
        ]
        if totalCount > 0 {
            hdr.append(palette.m(localeStore.ui(_Uk.inspector_node_rules_count, "count", "\(totalCount)"), _fs(20, 1, 25))
                .flxPadH(6).flxFrame(height: 16).craftCapsuleBg(palette.badgeFill))
        }
        hdr.append(flxSpacer(4))

        @MainActor func policyBlock(titleId: Int, hintId: Int, emptyId: Int, items: [UserRuleConditionView], isAllowOnly: Bool) -> AnyView {
            let bit = isAllowOnly ? 2 : 4
            let isApp = (bag.wrappedValue.i & bit) != 0
            let inputBinding = Binding<String>(
                get: { isAllowOnly ? bag.wrappedValue.s0 : bag.wrappedValue.s1 },
                set: { if isAllowOnly { bag.wrappedValue.s0 = $0 } else { bag.wrappedValue.s1 = $0 } }
            )
            let canAdd = RuleTargetFormatter.parseNodePolicyCondition(from: inputBinding.wrappedValue, isApp: isApp) != nil && !viewModel.isMutatingRule
            func submit() {
                guard let condition = RuleTargetFormatter.parseNodePolicyCondition(from: inputBinding.wrappedValue, isApp: isApp) else { return }
                inputBinding.wrappedValue = ""
                flxTask { _ = await viewModel.addNodePolicyCondition(for: nodeName, condition: condition, toAllowOnly: isAllowOnly) }
            }
            let listPart: AnyView = items.isEmpty
                ? palette.u(localeStore, emptyId, _fs(22, 0, 23)).flxPad(.vertical, 2)
                : flxVC(2, items.enumerated().map { idx, item in
                    let rmMenu: [FlxMenuItem] = [.item(localeStore.ui(_Uk.inspector_policy_remove), icon: "trash", destructive: true, disabled: viewModel.isMutatingRule) {
                        flxTask { _ = await viewModel.removeNodePolicyCondition(for: nodeName, at: idx, fromAllowOnly: isAllowOnly) }
                    }]
                    return _flxIntState(0) { hst in
                        let isHov = (hst.wrappedValue & 1) != 0, isMenuHov = (hst.wrappedValue & 2) != 0
                        return flxH4(6, palette.ic(symbolName(item.conditionType), _fs(20, 1, 23)).flxFrame(width: 14), flxText(item.value, 11, .regular, palette.textPrimary, item.conditionType == "app_process" ? .default : .monospaced)
                            .flxLineLimit(1, trunc: .middle).flxHelp(item.value).ltrTechnicalField(), flxSpacer(4), flxMenu(rmMenu, label: flxIcon("ellipsis", 10.5, .medium, isMenuHov ? palette.textPrimary : palette.textSecondary)
                            .flxFrame(width: 20, height: 18).craftBg(isMenuHov ? palette.rowSelectedFill : .clear, radius: 4), fixed: true)
                        .flxHelp(localeStore.ui(_Uk.inspector_policy_actions_help))
                        .flxOpacity(isHov || isMenuHov ? 1 : 0).flxHover { _flxSetBit(hst, 2, $0) })
                        .flxPad(6, 4).craftBg(isHov ? palette.rowHoverFill : palette.inputFill.opacity(0.6), radius: 6).flxShapeRR(6)
                        .flxHover { _flxSetBit(hst, 1, $0) }.flxContextMenu(rmMenu)
                    }
                })
            return flxV4(6, palette.u(localeStore, titleId, _fs(23, 2, 21)), palette.u(localeStore, hintId, _fs(21, 0, 23, 2)), listPart, flxH3(4, _flxPlainBtn(palette.u(localeStore, isApp ? _Uk.inspector_policy_kind_app : _Uk.inspector_policy_kind_target, _fs(20, 1, 22))
                    .flxPill(palette, 24, 6, 17, 18, 6)) { bag.wrappedValue.i ^= bit }, flxTextField(localeStore.ui(isApp ? _Uk.inspector_policy_input_app : _Uk.inspector_policy_input_domain), text: inputBinding, size: 11, color: palette.textPrimary, onSubmit: submit).flxPill(palette, 24, 7, 9, 6, 6), _flxPlainBtn(flxIcon("plus", 10.5, .semibold, canAdd ? palette.accent : palette.textTertiary)
                    .flxFrame(width: 24, height: 24).flxBox(palette, 9, 6, 6), action: submit).flxDisabled(!canAdd).flxHelp(localeStore.ui(_Uk.inspector_policy_add_btn))))
        }

        var cardItems: [AnyView] = [_flxPlainBtn(flxHL(6, hdr).flxShapeRect()) { bag.wrappedValue.i ^= 1 }]
        if isExpanded {
            cardItems.append(flxV3(12,
                policyBlock(titleId: _Uk.inspector_allow_only_title, hintId: _Uk.inspector_allow_only_hint, emptyId: _Uk.inspector_allow_only_empty, items: allowItems, isAllowOnly: true),
                palette.div(),
                policyBlock(titleId: _Uk.inspector_direct_bypass_title, hintId: _Uk.inspector_direct_bypass_hint, emptyId: _Uk.inspector_direct_bypass_empty, items: bypassItems, isAllowOnly: false)
            ).flxPad(.top, 8))
        }
        return flxVL(0, cardItems).flxPad(10).craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}
#endif
