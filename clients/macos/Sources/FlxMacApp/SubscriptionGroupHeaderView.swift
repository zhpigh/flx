// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Formats a compact single-line subscription quota + reset summary such as
/// `"已用 5.89 / 200 GB · 31 天后重置"` using system sans-serif tabular digits.
@MainActor
func formatCompactSubscriptionMeta(
    subscription: SubscriptionMetaView?,
    infoNodes: [OutboundNode],
    localeStore: GlobalLocaleStore
) -> String? {
    var parts: [String] = []
    if let sub = subscription, let total = sub.totalBytes, total > 0 {
        let usedStr = stripTrailingZeroDecimals(TrafficFormatter.formatBytes(sub.usedBytes ?? 0))
        let totalStr = stripTrailingZeroDecimals(TrafficFormatter.formatBytes(total))
        let usedUnit = usedStr.split(separator: " ").last.map(String.init)
        let totalUnit = totalStr.split(separator: " ").last.map(String.init)
        let compactUsed: String
        if let u = usedUnit, u == totalUnit, usedStr.hasSuffix(" \(u)") {
            compactUsed = String(usedStr.dropLast(u.count + 1))
        } else {
            compactUsed = usedStr
        }
        parts.append(localeStore.ui("nodes.sub_used_quota", params: ["used": compactUsed, "total": totalStr]))
    }
    if let days = infoNodes.compactMap({ PlaceholderNodeDetector.parseResetDays(from: $0.name) }).first {
        parts.append(localeStore.ui("nodes.reset_days_compact", params: ["days": "\(days)"]))
    } else if let expiry = subscription?.formattedExpiryDate {
        parts.append(expiry)
    }
    return parts.isEmpty ? nil : parts.joined(separator: " · ")
}

private func stripTrailingZeroDecimals(_ raw: String) -> String {
    raw.replacingOccurrences(of: ".00 ", with: " ").replacingOccurrences(of: ".0 ", with: " ")
}

/// Ultra-thin (`2.5 pt`) pure-neutral monochrome quota progress bar (zero chromatic tint).
@inline(never)
func CraftThinProgressBar(ratio: Double, palette: FlxCraftPalette) -> AnyView {
    let clamped = min(1.0, max(0.0, ratio))
    return AnyView(
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule()
                    .fill(palette.isDark ? Color.white.opacity(0.09) : Color.black.opacity(0.08))
                Capsule()
                    .fill(palette.textSecondary.opacity(palette.isDark ? 0.72 : 0.65))
                    .frame(width: max(clamped > 0 ? 3 : 0, geo.size.width * CGFloat(clamped)))
            }
        }
        .frame(height: 2.5)
    )
}

/// Collapsible subscription/node group header:
/// - Humanizes bare-domain subscription titles (`resourcemap.lol` -> `Resourcemap`)
/// - Compact 1-line quota/reset readout + ultra-thin monochrome progress bar
/// - Clean hover `···` menu + native `.contextMenu`
struct SubscriptionGroupHeader: View {
    let title: String
    let count: Int
    let subscription: SubscriptionMetaView?
    var infoNodes: [OutboundNode] = []
    let isManualGroup: Bool
    let isRealSubscription: Bool
    let isCollapsed: Bool
    let containsActiveOutbound: Bool
    let isDropTargeted: Bool
    let isBusy: Bool
    let hasRoutableNodes: Bool
    let hasTimedOutNodes: Bool
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onToggle: () -> Void
    let onRefreshSubscription: (() -> Void)?
    let onTestGroup: () -> Void
    let onManageSubscriptions: () -> Void
    let onAddNode: () -> Void
    let onCleanTimedOut: () -> Void
    let onDeleteGroup: () -> Void

    @State private var isHeaderHovered: Bool = false
    @State private var isMenuHovered: Bool = false

    private var displayTitle: String {
        isManualGroup ? title : NodeDisplayFormatter.humanizedSubscriptionTitle(title, localeStore: localeStore)
    }

    private var compactMetaLine: String? {
        formatCompactSubscriptionMeta(subscription: subscription, infoNodes: infoNodes, localeStore: localeStore)
    }

    private var headerFill: Color {
        if isDropTargeted { return palette.accent.opacity(palette.isDark ? 0.14 : 0.10) }
        if isHeaderHovered { return palette.rowHoverFill }
        if containsActiveOutbound && isCollapsed { return palette.accent.opacity(palette.isDark ? 0.08 : 0.055) }
        return .clear
    }

    private var headerBorderColor: Color {
        if isDropTargeted { return palette.accent.opacity(0.65) }
        if isHeaderHovered { return palette.cardBorder }
        if containsActiveOutbound && isCollapsed { return palette.accent.opacity(0.28) }
        return .clear
    }

    var body: AnyView {
        var btnItems: [AnyView] = [
            flxIcon(isCollapsed ? "chevron.right" : "chevron.down", 9, .semibold, isHeaderHovered ? palette.textSecondary : palette.textTertiary).flxFrame(width: 10),
            flxText(displayTitle, 11.5, containsActiveOutbound ? .semibold : .medium, containsActiveOutbound || isHeaderHovered ? palette.textPrimary : palette.textSecondary).flxLineLimit(1)
        ]
        if containsActiveOutbound { btnItems.append(CraftStatusDot(color: palette.statusGreen.opacity(0.9), size: 5)) }
        btnItems.append(flxNumericText("\(count)", 10.5, .regular, palette.textTertiary).ltrTechnicalField())
        btnItems.append(flxSpacer(4))

        var rows: [AnyView] = [
            flxHList(spacing: 4, [
                _flxPlainBtn(flxHList(spacing: 5, btnItems).flxShapeRect(), action: onToggle),
                Menu { groupMenuItems } label: {
                    flxIcon("ellipsis", 11, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 22, height: 20).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 5).flxShapeRR(5)
                }
                .flxBorderlessMenu(hiddenIndicator: true).flxFixed(horizontal: true, vertical: true)
                .flxHelp(localeStore.ui("nodes.group_actions_help"))
                .flxOpacity(isHeaderHovered || isMenuHovered ? 1 : 0).flxHover { isMenuHovered = $0 }
            ])
        ]
        if let meta = compactMetaLine {
            rows.append(
                flxNumericText(meta, 10, .regular, palette.textTertiary)
                    .flxLineLimit(1, trunc: .tail)
                    .flxPad(.leading, 15)
            )
        }
        if let ratio = subscription?.usageRatio {
            rows.append(
                CraftThinProgressBar(ratio: ratio, palette: palette)
                    .flxPad(.leading, 15).flxPad(.trailing, 6).flxPad(.top, 2)
            )
        }

        return flxVList(alignment: .leading, spacing: 3, rows)
            .flxPad(flxEdge(8, 6))
            .craftBoxSurface(fill: headerFill, border: headerBorderColor, radius: 8, lineWidth: isDropTargeted ? 1.0 : 0.5)
            .flxShapeRR(8)
            .animation(.easeOut(duration: 0.12), value: isHeaderHovered)
            .animation(.easeOut(duration: 0.12), value: isDropTargeted)
            .flxHover { isHeaderHovered = $0 }
            .contextMenu { groupMenuItems }
            .flxAny()
    }

    @ViewBuilder
    private var groupMenuItems: some View {
        if isRealSubscription, let onRefreshSubscription {
            Button(action: onRefreshSubscription) {
                Label(localeStore.ui("subs.refresh_one"), systemImage: "arrow.clockwise")
            }
            .flxDisabled(isBusy)
        }
        Button(action: onTestGroup) {
            Label(localeStore.ui("nodes.ctx_test_group"), systemImage: "gauge.with.needle")
        }
        .flxDisabled(isBusy || !hasRoutableNodes)
        if isManualGroup {
            Button(action: onAddNode) {
                Label(localeStore.ui("nodes.ctx_add_node"), systemImage: "plus")
            }
            Button(action: onCleanTimedOut) {
                Label(localeStore.ui("subs.clean_timeout"), systemImage: "bolt.slash")
            }
            .flxDisabled(isBusy || !hasTimedOutNodes)
        } else {
            Button(action: onManageSubscriptions) {
                Label(localeStore.ui("subs.manage"), systemImage: "rectangle.stack")
            }
        }
        Divider()
        Button(role: .destructive, action: onDeleteGroup) {
            Label(localeStore.ui(isManualGroup ? "subs.clear_manual_menu" : "subs.delete_menu"), systemImage: "trash")
        }
        .flxDisabled(isBusy)
    }
}

/// Drop delegate handling drag-and-drop reordering strictly between real subscription group headers.
struct SubscriptionGroupDropDelegate: DropDelegate {
    let targetGroup: String
    @Binding var draggingGroup: String?
    @Binding var dropTargetGroup: String?
    let onReorder: (String, String) -> Void

    func validateDrop(info: DropInfo) -> Bool {
        if let draggingGroup { return draggingGroup != targetGroup }
        return info.hasItemsConforming(to: [.plainText])
    }

    func dropEntered(info: DropInfo) {
        if draggingGroup != targetGroup { dropTargetGroup = targetGroup }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        draggingGroup == targetGroup ? DropProposal(operation: .cancel) : DropProposal(operation: .move)
    }

    func dropExited(info: DropInfo) {
        if dropTargetGroup == targetGroup { dropTargetGroup = nil }
    }

    func performDrop(info: DropInfo) -> Bool {
        dropTargetGroup = nil
        if let source = draggingGroup {
            draggingGroup = nil
            guard source != targetGroup else { return false }
            onReorder(source, targetGroup)
            return true
        }
        guard let provider = info.itemProviders(for: [.plainText]).first else { return false }
        let target = targetGroup
        let reorder = onReorder
        provider.loadItem(forTypeIdentifier: UTType.plainText.identifier, options: nil) { item, _ in
            let text: String? = (item as? Data).flatMap { String(data: $0, encoding: .utf8) } ?? (item as? String)
            guard let source = text, !source.isEmpty, source != target else { return }
            DispatchQueue.main.async { reorder(source, target) }
        }
        return true
    }
}

extension View {
    func subscriptionGroupReorderable(
        enabled: Bool,
        group: String,
        draggingGroup: Binding<String?>,
        dropTargetGroup: Binding<String?>,
        onReorder: @escaping (String, String) -> Void
    ) -> AnyView {
        _flxReorderable(AnyView(self), enabled: enabled, group: group, draggingGroup: draggingGroup, dropTargetGroup: dropTargetGroup, onReorder: onReorder)
    }
}

@inline(never)
private func _flxReorderable(
    _ content: AnyView,
    enabled: Bool,
    group: String,
    draggingGroup: Binding<String?>,
    dropTargetGroup: Binding<String?>,
    onReorder: @escaping (String, String) -> Void
) -> AnyView {
    guard enabled else { return content }
    return AnyView(
        content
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
    )
}
