// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Native grouped node sections and macOS 14 `ContentUnavailableView` onboarding inside `ConnectView`'s `Form`.
struct NodeListSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: some View {
        if viewModel.userNodes.isEmpty {
            Section {
                ContentUnavailableView {
                    Label(localeStore.ui("nodes.empty_title"), systemImage: "network")
                } description: {
                    Text(localeStore.ui("nodes.empty_hint"))
                } actions: {
                    Button(localeStore.ui("nodes.empty_cta")) {
                        viewModel.lastAddError = nil
                        viewModel.lastSubFetchResult = nil
                        viewModel.lastImportResult = nil
                        viewModel.isAddSheetPresented = true
                    }
                    .buttonStyle(.borderedProminent)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 28)
            }
        } else {
            let defaultGroup = localeStore.ui("nodes.default_group")
            let sections = viewModel.groupedUserNodes(defaultGroupTitle: defaultGroup)

            if sections.isEmpty {
                Section {
                    ContentUnavailableView.search(text: viewModel.nodeSearchQuery)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 24)
                }
            } else {
                ForEach(sections) { section in
                    Section("\(section.title) (\(section.nodes.count))") {
                        ForEach(section.nodes) { node in
                            NativeNodeRow(
                                node: node,
                                isSelected: viewModel.status?.selectedOutbound == node.name,
                                latencyDisplay: viewModel.latencyDisplay(for: node),
                                localeStore: localeStore,
                                onSelect: { Task { await viewModel.selectNode(node.name) } },
                                onTestLatency: { Task { await viewModel.testLatency(names: [node.name]) } },
                                onDelete: { Task { await viewModel.removeNode(name: node.name) } }
                            )
                        }
                    }
                }
            }
        }
    }
}

private struct NativeNodeRow: View {
    let node: OutboundNode
    let isSelected: Bool
    let latencyDisplay: NodeLatencyDisplay
    let localeStore: GlobalLocaleStore
    let onSelect: () -> Void
    let onTestLatency: () -> Void
    let onDelete: () -> Void

    @State private var isHovered: Bool = false

    var body: some View {
        Button(action: onSelect) {
            HStack(spacing: 10) {
                Text(node.protocolShortBadge)
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(isSelected ? Color.accentColor : .secondary)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(.quaternary, in: Capsule())
                    .frame(width: 54, alignment: .leading)
                    .ltrTechnicalField()

                Text(node.name)
                    .font(.body)
                    .fontWeight(isSelected ? .medium : .regular)
                    .foregroundStyle(.primary)
                    .lineLimit(1)

                Spacer(minLength: 8)

                Text(latencyText(for: latencyDisplay, localeStore: localeStore))
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(nativeLatencyColor(for: latencyDisplay))
                    .ltrTechnicalField()

                Image(systemName: "checkmark")
                    .font(.callout.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .opacity(isSelected ? 1.0 : 0.0)
                    .frame(width: 14)
            }
            .padding(.vertical, 2)
            .padding(.horizontal, 4)
            .background(
                isHovered ? AnyShapeStyle(.quaternary.opacity(0.6)) : AnyShapeStyle(.clear),
                in: RoundedRectangle(cornerRadius: 6)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            isHovered = hovering
        }
        .contextMenu {
            Button(localeStore.ui("nodes.ctx_test"), action: onTestLatency)
            Button(localeStore.ui("nodes.ctx_delete"), role: .destructive, action: onDelete)
        }
    }
}
