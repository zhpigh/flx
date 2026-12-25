// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// iOS Nodes management screen:
/// - Pinned top "Auto Select (Fastest)" row (`auto:fastest`) skipping info banner placeholders
/// - Decoupled sorting (`Sort`) and filtering (`Filter` + search)
/// - Zero bare trash icons: destructive removal lives strictly inside swipe-left actions,
///   long-press contextMenu, and the `...` overflow menu.
public struct FlxIosNodesView: View {
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    private let palette: FlxIosPalette

    public init(
        viewModel: FlxIosViewModel,
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store(),
        palette: FlxIosPalette
    ) {
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.palette = palette
    }

    public var body: some View {
        VStack(spacing: 12) {
            controlsBar
            List {
                Section("Default Exit") {
                    autoSelectRow
                }
                Section("Custom Outbound Groups") {
                    FlxIosOutboundGroupsView(store: wave3031Store, nodes: viewModel.nodes, palette: palette)
                }
                Section("Nodes") {
                    ForEach(viewModel.visibleNodes) { node in
                        nodeRow(node)
                            .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                                Button(role: .destructive) {
                                    viewModel.removeNode(name: node.name)
                                } label: {
                                    Text("Remove")
                                }
                            }
                            .contextMenu {
                                Button("Use as Exit") {
                                    viewModel.selectedOutbound = node.name
                                }
                                Button("Rule-Only Policy") {
                                    viewModel.nodePolicies[node.name] = FlxNodePolicy(
                                        nodeName: node.name,
                                        modeOverride: .ruleOnly
                                    )
                                }
                                Button("Remove Node", role: .destructive) {
                                    viewModel.removeNode(name: node.name)
                                }
                            }
                    }
                }
            }
        }
        .background(palette.bgCanvas.color)
    }

    private var controlsBar: some View {
        VStack(spacing: 10) {
            TextField("Filter by node, region, or protocol", text: $viewModel.searchQuery)
                .font(.system(size: FlxMobileMetrics.minInputFontPt))
                .padding(10)
                .background(palette.bgSubtle.color)
                .clipShape(RoundedRectangle(cornerRadius: 10))

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 10) {
                    Menu {
                        ForEach(FlxNodeFilterScope.allCases) { scope in
                            Button(scope.rawValue.capitalized) { viewModel.filterScope = scope }
                        }
                    } label: {
                        Text("Filter: \(viewModel.filterScope.rawValue)")
                            .font(.system(size: 13, weight: .medium))
                            .lineLimit(1)
                            .foregroundColor(palette.textSecondary.color)
                            .padding(.horizontal, 12)
                            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                            .background(palette.bgSubtle.color)
                            .clipShape(Capsule())
                    }

                    Menu {
                        ForEach(FlxNodeSortMode.allCases) { sort in
                            Button(sort.rawValue.capitalized) { viewModel.sortMode = sort }
                        }
                    } label: {
                        Text("Sort: \(viewModel.sortMode.rawValue)")
                            .font(.system(size: 13, weight: .medium))
                            .lineLimit(1)
                            .foregroundColor(palette.textSecondary.color)
                            .padding(.horizontal, 12)
                            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                            .background(palette.bgSubtle.color)
                            .clipShape(Capsule())
                    }
                }
            }
        }
        .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
        .padding(.top, 12)
    }

    private var autoSelectRow: some View {
        Button {
            viewModel.selectAutoFastest()
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Auto Select (Fastest)")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    Text(viewModel.fastestEligibleNode.map { "Current: \($0.name)" } ?? "No eligible nodes")
                        .font(.system(size: 12))
                        .foregroundColor(palette.textSecondary.color)
                }
                Spacer()
                if viewModel.isAutoSelectActive {
                    Image(systemName: "checkmark")
                        .foregroundColor(palette.accent.color)
                }
            }
            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
        }
    }

    private func nodeRow(_ node: FlxOutboundNode) -> some View {
        HStack(spacing: 10) {
            Button {
                viewModel.selectedOutbound = node.name
            } label: {
                HStack(spacing: 10) {
                    Text(node.regionIso)
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .foregroundColor(palette.textPrimary.color)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 3)
                        .background(palette.bgSubtle.color)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(node.name)
                            .font(.system(size: 15, weight: .medium))
                            .foregroundColor(palette.textPrimary.color)
                        Text(node.proto)
                            .font(.system(size: 12))
                            .foregroundColor(palette.textSecondary.color)
                    }
                    Spacer()
                    Text(FlxLatencyFormatter.formatMs(node.lastRttMs))
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundColor(palette.textSecondary.color)
                }
                .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
            }

            Menu {
                Button("Node Exclusive Rules") {
                    viewModel.nodePolicies[node.name] = viewModel.nodePolicies[node.name]
                        ?? FlxNodePolicy(nodeName: node.name)
                }
                Button("Remove Node", role: .destructive) {
                    viewModel.removeNode(name: node.name)
                }
            } label: {
                Image(systemName: "ellipsis")
                    .foregroundColor(palette.textSecondary.color)
                    .frame(width: FlxMobileMetrics.minTouchTargetPt, height: FlxMobileMetrics.minTouchTargetPt)
            }
        }
    }
}
#endif
