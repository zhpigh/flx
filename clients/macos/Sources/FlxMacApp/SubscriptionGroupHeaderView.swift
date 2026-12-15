// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Collapsible subscription/node group header:
/// - Clean default appearance (zero exposed trash buttons); reveals subtle hover highlight box + `···` menu.
/// - Full native `.contextMenu` with group-specific actions (real subscription vs manual import).
/// - Soft active indicator when the group contains the current default exit, plus drag-target highlight.
struct SubscriptionGroupHeader: View {
    let title: String
    let count: Int
    let subscription: SubscriptionMetaView?
    let isManualGroup: Bool
    let isRealSubscription: Bool
    let isCollapsed: Bool
    let containsActiveOutbound: Bool
    let isDropTargeted: Bool
    let isBusy: Bool
    let hasRoutableNodes: Bool
    let hasTimedOutNodes: Bool
    let palette: FlxCraftPalette
    let localeStore: GlobalLocaleStore
    let onToggle: () -> Void
    let onRefreshSubscription: (() -> Void)?
    let onTestGroup: () -> Void
    let onManageSubscriptions: () -> Void
    let onAddNode: () -> Void
    let onCleanTimedOut: () -> Void
    let onDeleteGroup: () -> Void

    @State private var isHeaderHovered: Bool = false
    @State private var isMenuHovered: Bool = false

    private var quotaSummary: String? {
        guard let sub = subscription else { return nil }
        let parts = [sub.formattedQuota, sub.formattedExpiryDate].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private var headerFill: Color {
        if isDropTargeted {
            return palette.accent.opacity(palette.isDark ? 0.14 : 0.10)
        }
        if isHeaderHovered {
            return palette.rowHoverFill
        }
        if containsActiveOutbound && isCollapsed {
            return palette.accent.opacity(palette.isDark ? 0.08 : 0.055)
        }
        return .clear
    }

    private var headerBorderColor: Color {
        if isDropTargeted {
            return palette.accent.opacity(0.65)
        }
        if isHeaderHovered {
            return palette.cardBorder
        }
        if containsActiveOutbound && isCollapsed {
            return palette.accent.opacity(0.28)
        }
        return .clear
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
                Button(action: onToggle) {
                    HStack(spacing: 5) {
                        Image(systemName: isCollapsed ? "chevron.right" : "chevron.down")
                            .font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(isHeaderHovered ? palette.textSecondary : palette.textTertiary)
                            .frame(width: 10)

                        Text(title)
                            .font(.system(size: 11.5, weight: containsActiveOutbound ? .semibold : .medium))
                            .foregroundStyle(
                                containsActiveOutbound || isHeaderHovered
                                    ? palette.textPrimary
                                    : palette.textSecondary
                            )
                            .lineLimit(1)

                        if containsActiveOutbound {
                            CraftStatusDot(color: palette.statusGreen.opacity(0.9), size: 5)
                        }

                        Text("\(count)")
                            .font(.system(size: 10.5, design: .monospaced))
                            .foregroundStyle(palette.textTertiary)
                            .ltrTechnicalField()

                        Spacer(minLength: 4)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                Menu {
                    groupMenuItems
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 22, height: 20)
                        .background(
                            isMenuHovered ? palette.rowSelectedFill : .clear,
                            in: RoundedRectangle(cornerRadius: 5, style: .continuous)
                        )
                        .contentShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .help(localeStore.ui("nodes.group_actions_help"))
                .opacity(isHeaderHovered || isMenuHovered ? 1 : 0)
                .onHover { isMenuHovered = $0 }
            }

            if let quota = quotaSummary {
                Text(quota)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(palette.textTertiary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .padding(.leading, 15)
                    .ltrTechnicalField()
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(headerFill, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(headerBorderColor, lineWidth: isDropTargeted ? 1.0 : 0.5)
        }
        .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
        .animation(.easeOut(duration: 0.12), value: isHeaderHovered)
        .animation(.easeOut(duration: 0.12), value: isDropTargeted)
        .onHover { isHeaderHovered = $0 }
        .contextMenu { groupMenuItems }
    }

    @ViewBuilder
    private var groupMenuItems: some View {
        if isRealSubscription {
            if let onRefreshSubscription {
                Button(action: onRefreshSubscription) {
                    Label(localeStore.ui("subs.refresh_one"), systemImage: "arrow.clockwise")
                }
                .disabled(isBusy)
            }

            Button(action: onTestGroup) {
                Label(localeStore.ui("nodes.ctx_test_group"), systemImage: "gauge.with.needle")
            }
            .disabled(isBusy || !hasRoutableNodes)

            Button(action: onManageSubscriptions) {
                Label(localeStore.ui("subs.manage"), systemImage: "rectangle.stack")
            }

            Divider()

            Button(role: .destructive, action: onDeleteGroup) {
                Label(localeStore.ui("subs.delete_menu"), systemImage: "trash")
            }
            .disabled(isBusy)
        } else if isManualGroup {
            Button(action: onTestGroup) {
                Label(localeStore.ui("nodes.ctx_test_group"), systemImage: "gauge.with.needle")
            }
            .disabled(isBusy || !hasRoutableNodes)

            Button(action: onAddNode) {
                Label(localeStore.ui("nodes.ctx_add_node"), systemImage: "plus")
            }

            Button(action: onCleanTimedOut) {
                Label(localeStore.ui("subs.clean_timeout"), systemImage: "bolt.slash")
            }
            .disabled(isBusy || !hasTimedOutNodes)

            Divider()

            Button(role: .destructive, action: onDeleteGroup) {
                Label(localeStore.ui("subs.clear_manual_menu"), systemImage: "trash")
            }
            .disabled(isBusy)
        } else {
            Button(action: onTestGroup) {
                Label(localeStore.ui("nodes.ctx_test_group"), systemImage: "gauge.with.needle")
            }
            .disabled(isBusy || !hasRoutableNodes)

            Button(action: onManageSubscriptions) {
                Label(localeStore.ui("subs.manage"), systemImage: "rectangle.stack")
            }

            Divider()

            Button(role: .destructive, action: onDeleteGroup) {
                Label(localeStore.ui("subs.delete_menu"), systemImage: "trash")
            }
            .disabled(isBusy)
        }
    }
}

/// Drop delegate handling drag-and-drop reordering strictly between real subscription group headers.
struct SubscriptionGroupDropDelegate: DropDelegate {
    let targetGroup: String
    @Binding var draggingGroup: String?
    @Binding var dropTargetGroup: String?
    let onReorder: (String, String) -> Void

    func validateDrop(info: DropInfo) -> Bool {
        if let draggingGroup {
            return draggingGroup != targetGroup
        }
        return info.hasItemsConforming(to: [.plainText])
    }

    func dropEntered(info: DropInfo) {
        if draggingGroup != targetGroup {
            dropTargetGroup = targetGroup
        }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        guard draggingGroup != targetGroup else {
            return DropProposal(operation: .cancel)
        }
        return DropProposal(operation: .move)
    }

    func dropExited(info: DropInfo) {
        if dropTargetGroup == targetGroup {
            dropTargetGroup = nil
        }
    }

    func performDrop(info: DropInfo) -> Bool {
        dropTargetGroup = nil
        if let source = draggingGroup {
            draggingGroup = nil
            guard source != targetGroup else { return false }
            onReorder(source, targetGroup)
            return true
        }
        guard let provider = info.itemProviders(for: [.plainText]).first else {
            return false
        }
        let target = targetGroup
        let reorder = onReorder
        provider.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) { item, _ in
            let text: String?
            if let data = item as? Data {
                text = String(data: data, encoding: .utf8)
            } else if let str = item as? String {
                text = str
            } else {
                text = nil
            }
            guard let source = text, !source.isEmpty, source != target else { return }
            DispatchQueue.main.async {
                reorder(source, target)
            }
        }
        return true
    }
}

extension View {
    /// Conditionally enables drag-and-drop reordering for real subscription group headers only.
    @ViewBuilder
    func subscriptionGroupReorderable(
        enabled: Bool,
        group: String,
        draggingGroup: Binding<String?>,
        dropTargetGroup: Binding<String?>,
        onReorder: @escaping (String, String) -> Void
    ) -> some View {
        if enabled {
            self
                .onDrag {
                    draggingGroup.wrappedValue = group
                    return NSItemProvider(object: group as NSString)
                }
                .onDrop(
                    of: [.plainText],
                    delegate: SubscriptionGroupDropDelegate(
                        targetGroup: group,
                        draggingGroup: draggingGroup,
                        dropTargetGroup: dropTargetGroup,
                        onReorder: onReorder
                    )
                )
        } else {
            self
        }
    }
}
