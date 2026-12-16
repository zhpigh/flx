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

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var editing: OutboundGroupView? { viewModel.wave3031.editingGroup }
    private var canSave: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !selectedNodes.isEmpty && !viewModel.wave3031.isMutatingGroup
    }

    var body: AnyView {
        flxErase {
            FlxVStack(alignment: .leading, spacing: 14) {
                FlxHStack(spacing: 6) {
                    flxText(localeStore.ui(editing == nil ? "w31.new_group" : "w31.edit_group"), 17, .semibold, palette.textPrimary)
                        .flxTrack(-0.25)
                    Spacer()
                    keycapPill("Esc")
                    FlxBtn { viewModel.wave3031.isGroupSheetPresented = false } label: {
                        flxIcon("xmark", 11.5, .semibold, palette.textSecondary)
                            .flxFrame(width: 26, height: 26)
                            .craftBg(palette.inputFill, radius: 7)
                    }
                    .flxHelp(localeStore.ui("add.cancel"))
                }

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.group_name_label"), 12, .medium, palette.textSecondary)
                    TextField(localeStore.ui("w31.group_name_placeholder"), text: $name)
                        .flxPlainTextField()
                        .flxSetFont(flxFont(13))
                        .flxFg(palette.textPrimary)
                        .flxPad(flxEdge(10, 8))
                        .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 8)
                }

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.group_nodes_label"), 12, .medium, palette.textSecondary)
                    FlxScroll(.vertical, showsIndicators: true) {
                        flxVList(alignment: .leading, spacing: 3, viewModel.routableUserNodes.map { node in
                            let checked = selectedNodes.contains(node.name)
                            return FlxBtn {
                                if checked { selectedNodes.remove(node.name) } else { selectedNodes.insert(node.name) }
                            } label: {
                                FlxHStack(spacing: 8) {
                                    FlxZStack {
                                        flxRR(4)
                                            .fill(checked ? palette.accent : palette.inputFill)
                                            .flxFrame(width: 15, height: 15)
                                            .overlay { flxRR(4).strokeBorder(checked ? palette.accent : palette.cardBorder, lineWidth: 1) }
                                        if checked { flxIcon("checkmark", 9, .bold, palette.textOnAccent) }
                                    }
                                    flxText(node.name, 12.5, checked ? .semibold : .regular, palette.textPrimary)
                                        .flxLineLimit(1)
                                    Spacer(minLength: 4)
                                    flxText(
                                        node.protocolShortBadge,
                                        10,
                                        .regular,
                                        palette.textTertiary.opacity(palette.isDark ? 0.68 : 0.72),
                                        .monospaced
                                    )
                                    .ltrTechnicalField()
                                }
                                .flxPad(flxEdge(9, 6))
                                .craftBg(checked ? palette.rowSelectedFill : .clear, radius: 7)
                                .flxShapeRR(7)
                            }
                        })
                        .flxPad(6)
                        .flxPad(.bottom, 14)
                    }
                    .flxFrame(height: 150)
                    .overlay(alignment: .bottom) {
                        LinearGradient(
                            colors: [.clear, palette.inputFill.opacity(0.92)],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                        .frame(height: 24)
                        .allowsHitTesting(false)
                    }
                    .clipShape(flxRR(9))
                    .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 9)

                    if !selectedNodes.isEmpty {
                        FlxHStack(spacing: 6) {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                            flxText(
                                localeStore.ui("w31.pool_lock_hint", params: ["count": "\(selectedNodes.count)"]),
                                11.5, .regular, palette.textSecondary
                            )
                            .flxFixed(horizontal: false, vertical: true)
                        }
                    }
                }

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.strategy_label"), 12, .medium, palette.textSecondary)
                    CraftSegmentedControl(
                        options: OutboundGroupStrategy.allCases,
                        selection: strategy,
                        label: { localeStore.ui("w31.strategy.\($0.rawValue)") },
                        palette: palette,
                        equalWidth: true
                    ) { strategy = $0 }
                }

                FlxVStack(alignment: .leading, spacing: 6) {
                    flxText(localeStore.ui("w31.outage_label"), 12, .medium, palette.textSecondary)
                    CraftSegmentedControl(
                        options: OutagePolicy.allCases,
                        selection: outagePolicy,
                        label: { localeStore.ui("w31.outage.\($0.rawValue)") },
                        palette: palette,
                        equalWidth: true
                    ) { outagePolicy = $0 }
                }

                flxDivider(palette.hairline)

                FlxHStack(spacing: 8) {
                    if let editing {
                        CraftBorderedButton(
                            title: localeStore.ui("w31.group_delete"),
                            destructive: true,
                            height: 30,
                            horizontalPadding: 10,
                            palette: palette
                        ) {
                            Task {
                                _ = await viewModel.deleteOutboundGroup(groupId: editing.groupId)
                                viewModel.wave3031.isGroupSheetPresented = false
                            }
                        }
                    }
                    Spacer()
                    CraftBorderedButton(
                        title: localeStore.ui("add.cancel"),
                        height: 30,
                        horizontalPadding: 12,
                        palette: palette
                    ) {
                        viewModel.wave3031.isGroupSheetPresented = false
                    }
                    .keyboardShortcut(.cancelAction)

                    CraftPrimaryButton(
                        title: localeStore.ui("w31.save"),
                        shortcutBadge: "⌘↩",
                        height: 30,
                        horizontalPadding: 12,
                        fontSize: 12,
                        palette: palette,
                        disabled: !canSave
                    ) {
                        let ordered = viewModel.routableUserNodes.map(\.name).filter { selectedNodes.contains($0) }
                        let finalNodes = ordered.isEmpty ? Array(selectedNodes).sorted() : ordered
                        Task {
                            _ = await viewModel.saveOutboundGroup(
                                groupId: editing?.groupId,
                                name: name,
                                enabled: editing?.enabled ?? true,
                                nodeIds: finalNodes,
                                strategy: strategy,
                                outagePolicy: outagePolicy,
                                bindings: editing?.bindings ?? []
                            )
                        }
                    }
                    .keyboardShortcut(.return, modifiers: .command)
                }
            }
            .flxPad(20)
            .flxFrame(width: 460)
            .flxFillBg(palette.cardSurface)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
            .flxOnAppear {
                if let g = editing {
                    name = g.name
                    selectedNodes = Set(g.nodeIds)
                    strategy = g.strategy
                    outagePolicy = g.outagePolicy
                } else {
                    name = ""
                    selectedNodes = Set(viewModel.wave3031.draftGroupNodeIds)
                    strategy = .fastest
                    outagePolicy = .strictHold
                }
            }
        }
    }

    private func keycapPill(_ text: String) -> AnyView {
        flxText(text, 10, .medium, palette.textTertiary, .monospaced)
            .flxPad(.horizontal, 5.5)
            .flxFrame(height: 20)
            .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 5, lineWidth: 0.5)
            .ltrTechnicalField()
    }
}
