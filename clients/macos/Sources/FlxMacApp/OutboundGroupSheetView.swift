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
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !selectedNodes.isEmpty && !viewModel.wave3031.isMutatingGroup
    }

    var body: AnyView {
        let p = palette
        let header = flxHList(spacing: 6, [
            flxText(localeStore.ui(editing == nil ? "w31.new_group" : "w31.edit_group"), 17, .semibold, p.textPrimary).flxTrack(-0.25),
            flxSpacer(),
            flxText("Esc", 10, .medium, p.textTertiary, .monospaced)
                .flxPad(.horizontal, 5.5).flxFrame(height: 20)
                .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 5, lineWidth: 0.5).ltrTechnicalField(),
            _flxPlainBtn(flxIcon("xmark", 11.5, .semibold, p.textSecondary).flxFrame(width: 26, height: 26).craftBg(p.inputFill, radius: 7)) {
                viewModel.wave3031.isGroupSheetPresented = false
            }.flxHelp(localeStore.ui("add.cancel"))
        ])
        let nameField = flxVList(alignment: .leading, spacing: 6, [
            flxText(localeStore.ui("w31.group_name_label"), 12, .medium, p.textSecondary),
            TextField(localeStore.ui("w31.group_name_placeholder"), text: $name)
                .flxPlainTextField().flxSetFont(flxFont(13)).flxFg(p.textPrimary)
                .flxPad(flxEdge(10, 8)).craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 8)
        ])
        let nodeRows = viewModel.routableUserNodes.map { node -> AnyView in
            let checked = selectedNodes.contains(node.name)
            var boxItems: [AnyView] = [
                flxRR(4).fill(checked ? p.accent : p.inputFill).flxFrame(width: 15, height: 15)
                    .overlay { flxRR(4).strokeBorder(checked ? p.accent : p.cardBorder, lineWidth: 1) }.flxAny()
            ]
            if checked { boxItems.append(flxIcon("checkmark", 9, .bold, p.textOnAccent)) }
            return _flxPlainBtn(flxHList(spacing: 8, [
                flxZList(boxItems),
                flxText(node.name, 12.5, checked ? .semibold : .regular, p.textPrimary).flxLineLimit(1),
                flxSpacer(4),
                flxText(node.protocolShortBadge, 10, .regular, p.textTertiary.opacity(p.isDark ? 0.68 : 0.72), .monospaced).ltrTechnicalField()
            ]).flxPad(flxEdge(9, 6)).craftBg(checked ? p.rowSelectedFill : .clear, radius: 7).flxShapeRR(7)) {
                if checked { selectedNodes.remove(node.name) } else { selectedNodes.insert(node.name) }
            }
        }
        var nodeBlock: [AnyView] = [
            flxText(localeStore.ui("w31.group_nodes_label"), 12, .medium, p.textSecondary),
            flxScroll(.vertical, indicators: true, flxVList(alignment: .leading, spacing: 3, nodeRows).flxPad(6).flxPad(.bottom, 14))
                .flxFrame(height: 150)
                .overlay(alignment: .bottom) {
                    LinearGradient(colors: [.clear, p.inputFill.opacity(0.92)], startPoint: .top, endPoint: .bottom).frame(height: 24).allowsHitTesting(false)
                }
                .clipShape(flxRR(9)).craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 9)
        ]
        if !selectedNodes.isEmpty {
            nodeBlock.append(flxHList(spacing: 6, [
                CraftStatusDot(color: p.statusGreen, size: 5.5),
                flxText(localeStore.ui("w31.pool_lock_hint", params: ["count": "\(selectedNodes.count)"]), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
            ]))
        }
        let strats = OutboundGroupStrategy.allCases
        let policies = OutagePolicy.allCases
        var footItems: [AnyView] = []
        if let editing {
            footItems.append(CraftBorderedButton(title: localeStore.ui("w31.group_delete"), destructive: true, height: 30, horizontalPadding: 10, palette: p) {
                flxTask { _ = await viewModel.deleteOutboundGroup(groupId: editing.groupId); viewModel.wave3031.isGroupSheetPresented = false }
            })
        }
        footItems.append(flxSpacer())
        footItems.append(AnyView(CraftBorderedButton(title: localeStore.ui("add.cancel"), height: 30, horizontalPadding: 12, palette: p) {
            viewModel.wave3031.isGroupSheetPresented = false
        }.keyboardShortcut(.cancelAction)))
        footItems.append(AnyView(CraftPrimaryButton(title: localeStore.ui("w31.save"), shortcutBadge: "⌘↩", height: 30, horizontalPadding: 12, fontSize: 12, palette: p, disabled: !canSave) {
            let ordered = viewModel.routableUserNodes.map(\.name).filter { selectedNodes.contains($0) }
            let finalNodes = ordered.isEmpty ? flxSortStrings(Array(selectedNodes)) : ordered
            flxTask {
                _ = await viewModel.saveOutboundGroup(
                    groupId: editing?.groupId, name: name, enabled: editing?.enabled ?? true,
                    nodeIds: finalNodes, strategy: strategy, outagePolicy: outagePolicy, bindings: editing?.bindings ?? []
                )
            }
        }.keyboardShortcut(.return, modifiers: .command)))

        return AnyView(flxVList(alignment: .leading, spacing: 14, [
            header, nameField, flxVList(alignment: .leading, spacing: 6, nodeBlock),
            flxVList(alignment: .leading, spacing: 6, [
                flxText(localeStore.ui("w31.strategy_label"), 12, .medium, p.textSecondary),
                flxSegmented(labels: strats.map { localeStore.ui("w31.strategy.\($0.rawValue)") }, selected: strats.firstIndex(of: strategy) ?? 0, palette: p, equalWidth: true) { strategy = strats[$0] }
            ]),
            flxVList(alignment: .leading, spacing: 6, [
                flxText(localeStore.ui("w31.outage_label"), 12, .medium, p.textSecondary),
                flxSegmented(labels: policies.map { localeStore.ui("w31.outage.\($0.rawValue)") }, selected: policies.firstIndex(of: outagePolicy) ?? 0, palette: p, equalWidth: true) { outagePolicy = policies[$0] }
            ]),
            flxDivider(p.hairline),
            flxHList(spacing: 8, footItems)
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
