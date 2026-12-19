// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 31B modal for creating or editing a custom outbound exit group / constrained multi-select pool.
struct OutboundGroupSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var name: String = ""
    @State private var selectedNodes: Set<String> = []
    @State private var strategy: OutboundGroupStrategy = .fastest
    @State private var outagePolicy: OutagePolicy = .strictHold

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var editing: OutboundGroupView? { viewModel.wave3031.editingGroup }
    private var canSave: Bool {
        !_flxTrim(name).isEmpty && !selectedNodes.isEmpty && !viewModel.wave3031.isMutatingGroup
    }

    var body: AnyView {
        let p = palette
        let header = flxH4(6, p.u(localeStore, editing == nil ? "w31.new_group" : "w31.edit_group", _fs(34, 2, 21)).flxTrack(-0.25), flxSpacer(), p.m("Esc", _fs(20, 1, 23))
                .flxPadH(5.5).flxFrame(height: 20)
                .flxBox(p, 9, 6, 5).ltrTechnicalField(), _flxPlainBtn(p.ic("xmark", _fs(23, 2, 22)).flxFrame(width: 26, height: 26).flxBg(p, 9, 7)) {
                viewModel.wave3031.isGroupSheetPresented = false
            }.flxHelp(localeStore.ui(_Uk.add_cancel)))
        let nameField = flxV2(6, p.u(localeStore, _Uk.w31_group_name_label, _fs(24, 1, 22)), flxTextField(localeStore.ui(_Uk.w31_group_name_placeholder), text: $name, size: 13, color: p.textPrimary)
                .flxPad(10, 8).flxBox(p, 9, 5, 8))
        let nodeRows = viewModel.routableUserNodes.map { node -> AnyView in
            let checked = selectedNodes.contains(node.name)
            var boxItems: [AnyView] = [
                flxRR(4).fill(checked ? p.accent : p.inputFill).flxFrame(width: 15, height: 15)
                    .overlay { flxRR(4).strokeBorder(checked ? p.accent : p.cardBorder, lineWidth: 1) }.flxAny()
            ]
            if checked { boxItems.append(p.ic("checkmark", _fs(18, 3, 27))) }
            return _flxPlainBtn(flxH4(8, flxZList(boxItems), flxText(node.name, 12.5, checked ? .semibold : .regular, p.textPrimary).flxLineLimit(1), flxSpacer(4), flxText(node.protocolShortBadge, 10, .regular, p.textTertiary.opacity(p.isDark ? 0.68 : 0.72), .monospaced).ltrTechnicalField()).flxPad(9, 6).craftBg(checked ? p.rowSelectedFill : .clear, radius: 7).flxShapeRR(7)) {
                if checked { selectedNodes.remove(node.name) } else { selectedNodes.insert(node.name) }
            }
        }
        var nodeBlock: [AnyView] = [
            p.u(localeStore, _Uk.w31_group_nodes_label, _fs(24, 1, 22)),
            flxScroll(.vertical, indicators: true, flxVL(3, nodeRows).flxPad(6).flxPad(.bottom, 14))
                .flxFrame(height: 150)
                .flxOverlay(alignment: .bottom, AnyView(LinearGradient(colors: [.clear, p.inputFill.opacity(0.92)], startPoint: .top, endPoint: .bottom).frame(height: 24).allowsHitTesting(false)))
                .clipShape(flxRR(9)).flxBox(p, 9, 6, 9)
        ]
        if !selectedNodes.isEmpty {
            nodeBlock.append(flxH2(6, p.dot(28, 5.5), p.t(localeStore.ui(_Uk.w31_pool_lock_hint, "count", "\(selectedNodes.count)"), _fs(23, 0, 22, 2))))
        }
        let strats = OutboundGroupStrategy.allCases
        let policies = OutagePolicy.allCases
        var footItems: [AnyView] = []
        if let editing {
            footItems.append(p.ubt(localeStore, _Uk.w31_group_delete, nil, _bf(30, 10, 24, true, false)) { _ = await viewModel.deleteOutboundGroup(groupId: editing.groupId); viewModel.wave3031.isGroupSheetPresented = false })
        }
        footItems.append(flxSpacer())
        footItems.append(AnyView(p.ub(localeStore, _Uk.add_cancel, nil, _bf(30, 12, 24, false, false)) {
            viewModel.wave3031.isGroupSheetPresented = false
        }.keyboardShortcut(.cancelAction)))
        footItems.append(AnyView(CraftPrimaryButton(title: localeStore.ui(_Uk.w31_save), shortcutBadge: "⌘↩", height: 30, horizontalPadding: 12, fontSize: 12, palette: p, disabled: !canSave) {
            let ordered = viewModel.routableUserNodes.map(\.name).filter { selectedNodes.contains($0) }
            let finalNodes = ordered.isEmpty ? flxSortStrings(Array(selectedNodes)) : ordered
            flxTask {
                _ = await viewModel.saveOutboundGroup(
                    groupId: editing?.groupId, name: name, enabled: editing?.enabled ?? true,
                    nodeIds: finalNodes, strategy: strategy, outagePolicy: outagePolicy, bindings: editing?.bindings ?? []
                )
            }
        }.keyboardShortcut(.return, modifiers: .command)))

        return AnyView(flxVL(14, [
            header, nameField, flxVL(6, nodeBlock),
            flxV2(6, p.u(localeStore, _Uk.w31_strategy_label, _fs(24, 1, 22)), flxSegmented(labels: strats.map { localeStore.ui("w31.strategy.\($0.rawValue)") }, selected: strats.firstIndex(of: strategy) ?? 0, palette: p, equalWidth: true) { strategy = strats[$0] }),
            flxV2(6, p.u(localeStore, _Uk.w31_outage_label, _fs(24, 1, 22)), flxSegmented(labels: policies.map { localeStore.ui("w31.outage.\($0.rawValue)") }, selected: policies.firstIndex(of: outagePolicy) ?? 0, palette: p, equalWidth: true) { outagePolicy = policies[$0] }),
            p.div(),
            flxHL(8, footItems)
        ])
        .flxPad(20).flxFrame(width: 460).flxFillBg(p.cardSurface)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .flxOnAppear {
            if let g = editing {
                name = g.name; selectedNodes = Set(g.nodeIds); strategy = g.strategy; outagePolicy = g.outagePolicy
            } else {
                name = ""; selectedNodes = Set(viewModel.wave3031.draftGroupNodeIds); strategy = .fastest; outagePolicy = .strictHold
            }
        })
    }
}
