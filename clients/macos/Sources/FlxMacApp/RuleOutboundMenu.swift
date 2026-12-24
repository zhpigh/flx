// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Shared helper for service pack SF Symbols and outbound menu rendering across
/// `RulesPageView` and `AddRuleSheetView`.
enum RuleVisuals {
    static func serviceSymbol(for packId: String) -> String {
        switch _flxLow(packId) {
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
            items.append(.sub(localeStore.ui(_Uk.rules_target_section_nodes), icon: "server.rack", specific.map(entry)))
        }
    }
    return items
}

/// Crisp, Lux-compliant row for a single persistent four-layer routing rule:
/// - Zero exposed trash buttons: Edit / Move Up / Move Down / Delete live cleanly inside hover `···` + `.contextMenu`
/// - Subtle drag handle on hover + `.onDrag` / `.onDrop` priority reordering
@MainActor @inline(never)
func RuleRowView(
    rule: UserRuleView,
    isFirst: Bool,
    isLast: Bool,
    isDropTargeted: Bool,
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let title = RuleTargetFormatter.humanRuleTitle(for: rule, servicePacks: viewModel.servicePacks, localeStore: localeStore)
    let targetLabel = viewModel.humanizedRuleOutboundLabel(for: rule.outbound)
    let mut = viewModel.isMutatingRule
    let actionItems: [FlxMenuItem] = [
        .item(localeStore.ui(_Uk.rules_ctx_edit), icon: "pencil", disabled: mut) { viewModel.openEditRuleSheet(rule) },
        .item(localeStore.ui(_Uk.rules_ctx_move_up), icon: "arrow.up", disabled: isFirst || mut) { flxTask { await viewModel.moveRule(id: rule.id, by: -1) } },
        .item(localeStore.ui(_Uk.rules_ctx_move_down), icon: "arrow.down", disabled: isLast || mut) { flxTask { await viewModel.moveRule(id: rule.id, by: 1) } },
        .divider,
        .item(localeStore.ui(_Uk.rules_ctx_delete), icon: "trash", destructive: true, disabled: mut) { flxTask { await viewModel.deleteRule(id: rule.id) } }
    ]
    let outItems = buildRuleOutboundMenuItems(viewModel: viewModel, localeStore: localeStore, currentTarget: rule.outbound, showRttHint: true) { nextOutbound in
        flxTask { await viewModel.updateRuleOutbound(id: rule.id, outbound: nextOutbound) }
    }
    let icon = _ruleRowLeadingIcon(rule: rule, palette: palette)
    let subtitle = _ruleRowSubtitle(rule: rule, localeStore: localeStore)
    let capsuleColor: Color = !rule.enabled ? palette.textTertiary : (_flxLow(rule.outbound) == "reject" ? palette.statusRed : (_flxLow(rule.outbound) == "direct" ? palette.textSecondary : palette.textPrimary))

    return _flxIntState(0) { st in
        let isHovered = (st.wrappedValue & 1) != 0
        let isMenuHovered = (st.wrappedValue & 2) != 0
        let rowFill: Color = isDropTargeted ? palette.accent.opacity(palette.isDark ? 0.14 : 0.09) : (isHovered ? palette.rowHoverFill : .clear)
        return flxHL(10, [
            palette.ic("line.3.horizontal", _fs(20, 1, 23)).flxFrame(width: 12).flxOpacity(isHovered ? 0.85 : 0.22),
            icon.flxFrame(width: 22, height: 22),
            flxV2(2, flxText(title, 12.5, .medium, rule.enabled ? palette.textPrimary : palette.textTertiary).flxLineLimit(1, trunc: .middle), palette.t(subtitle, _fs(22, 0, 22, 1))),
            flxSpacer(8),
            flxMenu(actionItems, label: flxIcon("ellipsis", 11.5, .medium, isMenuHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 24, height: 24).craftBg(isMenuHovered ? palette.rowSelectedFill : .clear, radius: 6).flxShapeRR(6), fixed: true)
            .flxHelp(localeStore.ui(_Uk.rules_row_actions_help)).flxOpacity(isHovered || isMenuHovered ? 1 : 0).flxHover { _flxSetBit(st, 2, $0) },
            flxMenu(outItems, label: flxText(targetLabel, 11.5, .medium, capsuleColor).flxLineLimit(1), hiddenIndicator: false, fixed: true)
                .flxPill(palette, 24, 9, 17, 18, 12),
            CraftToggleSwitch(isOn: rule.enabled, activeColor: palette.accent, palette: palette, compact: true, disabled: mut, accessibilityLabel: title) { next in
                flxTask { await viewModel.toggleRule(id: rule.id, enabled: next) }
            }
        ])
        .flxPad(6, 8)
        .craftBoxSurface(fill: rowFill, border: isDropTargeted ? palette.accent.opacity(0.75) : .clear, radius: 7, lineWidth: isDropTargeted ? 1.0 : 0)
        .flxShapeRR(7).flxHover { _flxSetBit(st, 1, $0) }.flxContextMenu(actionItems)
    }
}

@MainActor @inline(never)
private func _ruleRowLeadingIcon(rule: UserRuleView, palette: FlxCraftPalette) -> AnyView {
    func sym(_ name: String) -> AnyView {
        flxZList([flxRR(6).fill(palette.badgeFill).flxFrame(width: 22, height: 22), palette.ic(name, _fs(22, 1, 22))])
    }
    switch _flxLow(rule.conditionType) {
    case "app_process":
        if let nsImg = InstalledAppsScanner.icon(forAppIdentifier: rule.conditionValue) {
            return AnyView(Image(nsImage: nsImg).resizable().interpolation(.high).aspectRatio(contentMode: .fit).flxFrame(width: 18, height: 18))
        }
        return sym("app")
    case "service_pack": return sym(RuleVisuals.serviceSymbol(for: rule.conditionValue))
    case "api_endpoint": return sym(RuleTargetFormatter.isMagicDnsRule(rule) ? "dot.radiowaves.left.and.right" : "point.3.connected.trianglepath.dotted")
    case "process_and_target":
        if let proc = rule.process, let nsImg = InstalledAppsScanner.icon(forAppIdentifier: proc) {
            return AnyView(Image(nsImage: nsImg).resizable().interpolation(.high).aspectRatio(contentMode: .fit).flxFrame(width: 18, height: 18))
        }
        return sym("app.badge")
    case "ip_cidr": return sym("network")
    default: return sym(RuleTargetFormatter.isMagicDnsRule(rule) ? "dot.radiowaves.left.and.right" : "globe")
    }
}

@MainActor
private func _ruleRowSubtitle(rule: UserRuleView, localeStore: GlobalLocaleStore) -> String {
    if RuleTargetFormatter.isMagicDnsRule(rule) { return RuleTargetFormatter.magicDnsSubtitle(for: rule, localeStore: localeStore) }
    switch _flxLow(rule.conditionType) {
    case "service_pack": return localeStore.ui(_Uk.rules_subtitle_service)
    case "app_process": return localeStore.ui((rule.includeChildren ?? true) ? "rules.subtitle_app_children" : "rules.subtitle_app")
    case "api_endpoint": return localeStore.ui(_Uk.rules_subtitle_api_endpoint)
    case "process_and_target": return localeStore.ui(_Uk.rules_subtitle_process_target)
    case "ip_cidr": return localeStore.ui(_Uk.rules_subtitle_cidr)
    default: return localeStore.ui(_Uk.rules_subtitle_domain)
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
