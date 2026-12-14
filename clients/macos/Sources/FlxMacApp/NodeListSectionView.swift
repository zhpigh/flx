// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Compact grouped node list and first-launch empty onboarding state for `ConnectView`.
struct NodeListSectionView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        if viewModel.userNodes.isEmpty {
            emptyNodesState
        } else {
            populatedList
        }
    }

    private var emptyNodesState: some View {
        VStack(spacing: 14) {
            Spacer(minLength: 20)

            ZStack {
                Circle()
                    .fill(palette.bgSubtle.swiftUIColor)
                    .frame(width: 56, height: 56)
                Image(systemName: "globe")
                    .font(.system(size: 24, weight: .regular))
                    .foregroundStyle(palette.accent.swiftUIColor)
            }

            Text(localeStore.ui("nodes.empty_hint"))
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 320)

            Button {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "plus")
                        .font(.system(size: 12.5, weight: .semibold))
                    Text(localeStore.ui("nodes.empty_cta"))
                        .font(.system(size: 13.5, weight: .semibold))
                }
                .foregroundStyle(palette.accentContrast.swiftUIColor)
                .padding(.horizontal, 18)
                .frame(height: 38)
                .background(
                    RoundedRectangle(cornerRadius: 9)
                        .fill(palette.accent.swiftUIColor)
                )
            }
            .buttonStyle(.plain)

            Spacer(minLength: 20)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private var populatedList: some View {
        let defaultGroup = localeStore.ui("nodes.default_group")
        let sections = viewModel.groupedUserNodes(defaultGroupTitle: defaultGroup)

        return VStack(spacing: 10) {
            if viewModel.userNodes.count > 5 {
                searchField
            }

            if isStaticSnapshot {
                nodeGroupsStack(sections)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            } else {
                ScrollView {
                    nodeGroupsStack(sections)
                        .padding(.bottom, 6)
                }
                .scrollIndicators(.automatic)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var searchField: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 12.5))
                .foregroundStyle(palette.textMuted.swiftUIColor)
            if isStaticSnapshot {
                Text(
                    viewModel.nodeSearchQuery.isEmpty
                        ? localeStore.ui("nodes.search_placeholder")
                        : viewModel.nodeSearchQuery
                )
                .font(.system(size: 12.5))
                .foregroundStyle(
                    viewModel.nodeSearchQuery.isEmpty
                        ? palette.textMuted.swiftUIColor
                        : palette.textPrimary.swiftUIColor
                )
                Spacer()
            } else {
                TextField(
                    localeStore.ui("nodes.search_placeholder"),
                    text: $viewModel.nodeSearchQuery
                )
                .textFieldStyle(.plain)
                .font(.system(size: 12.5))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                if !viewModel.nodeSearchQuery.isEmpty {
                    Button {
                        viewModel.nodeSearchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .padding(.horizontal, 11)
        .frame(height: 32)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(palette.bgSubtle.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private func nodeGroupsStack(_ sections: [NodeGroupSection]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(sections) { section in
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Text(section.title)
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                        Text("\(section.nodes.count)")
                            .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                            .monospacedDigit()
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(
                                Capsule().fill(palette.bgSubtle.swiftUIColor)
                            )
                    }
                    .padding(.horizontal, 4)

                    VStack(spacing: 0) {
                        ForEach(Array(section.nodes.enumerated()), id: \.element.id) { idx, node in
                            nodeRow(node)
                            if idx < section.nodes.count - 1 {
                                Rectangle()
                                    .fill(palette.borderHairline.swiftUIColor)
                                    .frame(height: 1)
                                    .padding(.leading, 14)
                            }
                        }
                    }
                    .background(
                        RoundedRectangle(cornerRadius: 11)
                            .fill(palette.bgElevated.swiftUIColor)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 11)
                            .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
                    )
                    .clipShape(RoundedRectangle(cornerRadius: 11))
                }
            }
        }
    }

    private func nodeRow(_ node: OutboundNode) -> some View {
        let isSelected = viewModel.status?.selectedOutbound == node.name
        let display = viewModel.latencyDisplay(for: node)
        let unselectedPillBg = palette.colorScheme == .dark
            ? palette.bgRaised.swiftUIColor
            : palette.bgSubtle.swiftUIColor

        return Button {
            Task { await viewModel.selectNode(node.name) }
        } label: {
            HStack(spacing: 10) {
                Text(node.protocolShortBadge)
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(
                        isSelected
                            ? palette.accent.swiftUIColor
                            : palette.textSecondary.swiftUIColor
                    )
                    .frame(minWidth: 46)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .background(
                        RoundedRectangle(cornerRadius: 5)
                            .fill(isSelected ? palette.accentSubtle.swiftUIColor : unselectedPillBg)
                    )
                    .ltrTechnicalField()

                Text(node.name)
                    .font(.system(size: 13.5, weight: isSelected ? .semibold : .regular))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)

                Spacer(minLength: 8)

                Text(latencyText(for: display, localeStore: localeStore))
                    .font(.system(size: 12.5, weight: .medium, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(latencyColor(for: display, palette: palette))
                    .ltrTechnicalField()

                Image(systemName: "checkmark")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(palette.accent.swiftUIColor)
                    .opacity(isSelected ? 1.0 : 0.0)
                    .frame(width: 16)
            }
            .padding(.horizontal, 14)
            .frame(height: 44)
            .background(isSelected ? palette.accentSubtle.swiftUIColor.opacity(0.45) : .clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button(localeStore.ui("nodes.ctx_test")) {
                Task { await viewModel.testLatency(names: [node.name]) }
            }
            Button(localeStore.ui("nodes.ctx_delete"), role: .destructive) {
                Task { await viewModel.removeNode(name: node.name) }
            }
        }
    }
}
