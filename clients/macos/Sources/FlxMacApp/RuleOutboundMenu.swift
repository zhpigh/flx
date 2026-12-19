// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Shared helper for service pack SF Symbols and outbound menu rendering across
/// `RulesPageView` and `AddRuleSheetView`.
enum RuleVisuals {
    static func serviceSymbol(for packId: String) -> String {
        switch packId.lowercased() {
        case "gemini", "openai", "claude": return "sparkles"
        case "tiktok", "netflix", "youtube": return "play.rectangle"
        case "github": return "chevron.left.forwardslash.chevron.right"
        case "china_direct": return "arrow.uturn.right"
        case "sensitive_direct": return "building.columns"
        default: return "square.stack.3d.up"
        }
    }

    @MainActor
    static func outboundMenuTitle(
        for target: String,
        viewModel: AppViewModel,
        localeStore: GlobalLocaleStore
    ) -> String {
        let base = viewModel.humanizedRuleOutboundLabel(for: target)
        if let rttText = viewModel.positiveRttText(forRuleTarget: target) {
            return "\(base) · \(rttText)"
        }
        return base
    }
}

/// Reusable grouped Menu items for selecting `auto:fastest` / `direct` / `reject` / `auto:<REGION>` / concrete nodes (M:N).
@MainActor @inline(never)
func buildRuleOutboundMenuItems(
    viewModel: AppViewModel,
    localeStore: GlobalLocaleStore,
    currentTarget: String,
    showRttHint: Bool = false,
    onSelect: @escaping (String) -> Void
) -> [FlxMenuItem] {
    let options = viewModel.ruleOutboundMenuOptions(currentTarget: currentTarget, includeRttHint: showRttHint)
    func entry(_ opt: RuleOutboundOption) -> FlxMenuItem {
        .item(opt.menuTitle, icon: opt.isSelected ? "checkmark" : nil) { onSelect(opt.wireTarget) }
    }
    var items: [FlxMenuItem] = []
    let primary = options.filter { $0.category == .defaultProxy || $0.category == .direct || $0.category == .reject }
    for opt in primary { items.append(entry(opt)) }

    let regions = options.filter { $0.category == .smartRegion }
    if !regions.isEmpty {
        if !items.isEmpty { items.append(.divider) }
        for opt in regions { items.append(entry(opt)) }
    }

    let specific = options.filter { $0.category == .specificNode }
    if !specific.isEmpty {
        if !items.isEmpty { items.append(.divider) }
        if specific.count <= 12 {
            for opt in specific { items.append(entry(opt)) }
        } else {
            var quick = Array(specific.prefix(8))
            if let sel = specific.first(where: \.isSelected),
               !quick.contains(where: { $0.id == sel.id }) {
                quick.append(sel)
            }
            for opt in quick { items.append(entry(opt)) }
            items.append(.sub(localeStore.ui("rules.target.section_nodes"), icon: "server.rack", specific.map(entry)))
        }
    }
    return items
}

/// Crisp, Lux-compliant row for a single persistent four-layer routing rule:
/// - Zero exposed trash buttons: Edit / Move Up / Move Down / Delete live cleanly inside hover `···` + `.contextMenu`
/// - Subtle drag handle on hover + `.onDrag` / `.onDrop` priority reordering
struct RuleRowView: View {
    let rule: UserRuleView
    let isFirst: Bool
    let isLast: Bool
    let isDropTargeted: Bool
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isHovered: Bool = false
    @State private var isMenuHovered: Bool = false

    var body: AnyView {
        let title = RuleTargetFormatter.humanRuleTitle(for: rule, servicePacks: viewModel.servicePacks, localeStore: localeStore)
        let targetLabel = viewModel.humanizedRuleOutboundLabel(for: rule.outbound)
        let actionItems = buildRuleActionMenuItems()
        let outItems = buildRuleOutboundMenuItems(viewModel: viewModel, localeStore: localeStore, currentTarget: rule.outbound, showRttHint: true) { nextOutbound in
            flxTask { await viewModel.updateRuleOutbound(id: rule.id, outbound: nextOutbound) }
        }
        return flxHList(spacing: 10, [
            flxIcon("line.3.horizontal", 10, .medium, palette.textTertiary).flxFrame(width: 12).flxOpacity(isHovered ? 0.85 : 0.22),
            leadingIcon.flxFrame(width: 22, height: 22),
            flxVL(2, [
                flxText(title, 12.5, .medium, rule.enabled ? palette.textPrimary : palette.textTertiary).flxLineLimit(1, trunc: .middle),
                flxText(subtitleText, 11, .regular, palette.textSecondary).flxLineLimit(1)
            ]),
            flxSpacer(8),
            flxMenu(actionItems, label: flxIcon("ellipsis", 11.5, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 24, height: 24).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 6).flxShapeRR(6), fixed: true)
            .flxHelp(localeStore.ui("rules.row_actions_help")).flxOpacity(isHovered || isMenuHovered ? 1 : 0).flxHover { isMenuHovered = $0 },
            flxMenu(outItems, label: flxText(targetLabel, 11.5, .medium, capsuleTextColor).flxLineLimit(1), hiddenIndicator: false, fixed: true)
                .flxPadH(9).flxFrame(height: 24).craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 12),
            CraftToggleSwitch(isOn: rule.enabled, activeColor: palette.accent, palette: palette, compact: true, disabled: viewModel.isMutatingRule, accessibilityLabel: title) { next in
                flxTask { await viewModel.toggleRule(id: rule.id, enabled: next) }
            }
        ])
        .flxPad(6, 8)
        .craftBoxSurface(fill: rowFill, border: isDropTargeted ? palette.accent.opacity(0.75) : .clear, radius: 7, lineWidth: isDropTargeted ? 1.0 : 0)
        .flxShapeRR(7).flxHover { isHovered = $0 }.flxContextMenu(actionItems)
    }

    private func buildRuleActionMenuItems() -> [FlxMenuItem] {
        let mut = viewModel.isMutatingRule
        return [
            .item(localeStore.ui("rules.ctx_edit"), icon: "pencil", disabled: mut) { viewModel.openEditRuleSheet(rule) },
            .item(localeStore.ui("rules.ctx_move_up"), icon: "arrow.up", disabled: isFirst || mut) { flxTask { await viewModel.moveRule(id: rule.id, by: -1) } },
            .item(localeStore.ui("rules.ctx_move_down"), icon: "arrow.down", disabled: isLast || mut) { flxTask { await viewModel.moveRule(id: rule.id, by: 1) } },
            .divider,
            .item(localeStore.ui("rules.ctx_delete"), icon: "trash", destructive: true, disabled: mut) { flxTask { await viewModel.deleteRule(id: rule.id) } }
        ]
    }

    private var rowFill: Color {
        if isDropTargeted {
            return palette.accent.opacity(palette.isDark ? 0.14 : 0.09)
        }
        return isHovered ? palette.rowHoverFill : .clear
    }

    private var leadingIcon: AnyView {
        switch rule.conditionType.lowercased() {
        case "app_process":
            if let nsImg = InstalledAppsScanner.icon(forAppIdentifier: rule.conditionValue) {
                return AnyView(Image(nsImage: nsImg)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .flxFrame(width: 18, height: 18))
            }
            return AnyView(symbolBadge("app"))
        case "service_pack":
            return AnyView(symbolBadge(RuleVisuals.serviceSymbol(for: rule.conditionValue)))
        case "api_endpoint":
            return AnyView(symbolBadge(RuleTargetFormatter.isMagicDnsRule(rule) ? "dot.radiowaves.left.and.right" : "point.3.connected.trianglepath.dotted"))
        case "process_and_target":
            if let proc = rule.process,
               let nsImg = InstalledAppsScanner.icon(forAppIdentifier: proc) {
                return AnyView(Image(nsImage: nsImg)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .flxFrame(width: 18, height: 18))
            }
            return AnyView(symbolBadge("app.badge"))
        case "ip_cidr":
            return AnyView(symbolBadge("network"))
        default:
            return AnyView(symbolBadge(RuleTargetFormatter.isMagicDnsRule(rule) ? "dot.radiowaves.left.and.right" : "globe"))
        }
    }

    @inline(never)
    private func symbolBadge(_ systemName: String) -> AnyView {
        flxZList([flxRR(6).fill(palette.badgeFill).flxFrame(width: 22, height: 22), flxIcon(systemName, 11, .medium, palette.textSecondary)])
    }

    private var subtitleText: String {
        if RuleTargetFormatter.isMagicDnsRule(rule) {
            return RuleTargetFormatter.magicDnsSubtitle(for: rule, localeStore: localeStore)
        }
        switch rule.conditionType.lowercased() {
        case "service_pack":
            return localeStore.ui("rules.subtitle_service")
        case "app_process":
            return localeStore.ui(
                (rule.includeChildren ?? true) ? "rules.subtitle_app_children" : "rules.subtitle_app"
            )
        case "api_endpoint":
            return localeStore.ui("rules.subtitle_api_endpoint")
        case "process_and_target":
            return localeStore.ui("rules.subtitle_process_target")
        case "ip_cidr":
            return localeStore.ui("rules.subtitle_cidr")
        default:
            return localeStore.ui("rules.subtitle_domain")
        }
    }

    private var capsuleTextColor: Color {
        guard rule.enabled else { return palette.textTertiary }
        switch rule.outbound.lowercased() {
        case "reject": return palette.statusRed
        case "direct": return palette.textSecondary
        default: return palette.textPrimary
        }
    }
}

/// Drop delegate handling drag-and-drop priority reordering between rule rows.
struct RuleRowDropDelegate: DropDelegate {
    static let dragPrefix = "flx-rule-id:"

    let targetRuleId: String
    @Binding var draggingRuleId: String?
    @Binding var dropTargetRuleId: String?
    let onReorder: (String, String) -> Void

    func validateDrop(info: DropInfo) -> Bool {
        if let draggingRuleId {
            return draggingRuleId != targetRuleId
        }
        return info.hasItemsConforming(to: [.plainText])
    }

    func dropEntered(info: DropInfo) {
        if draggingRuleId != targetRuleId {
            dropTargetRuleId = targetRuleId
        }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        guard draggingRuleId != targetRuleId else {
            return DropProposal(operation: .cancel)
        }
        return DropProposal(operation: .move)
    }

    func dropExited(info: DropInfo) {
        if dropTargetRuleId == targetRuleId {
            dropTargetRuleId = nil
        }
    }

    func performDrop(info: DropInfo) -> Bool {
        dropTargetRuleId = nil
        if let source = draggingRuleId {
            draggingRuleId = nil
            guard source != targetRuleId else { return false }
            onReorder(source, targetRuleId)
            return true
        }
        guard let provider = info.itemProviders(for: [.plainText]).first else {
            return false
        }
        let target = targetRuleId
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
            guard let raw = text, raw.hasPrefix(Self.dragPrefix) else { return }
            let source = String(raw.dropFirst(Self.dragPrefix.count))
            guard !source.isEmpty, source != target else { return }
            DispatchQueue.main.async {
                reorder(source, target)
            }
        }
        return true
    }
}
