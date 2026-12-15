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
        let base = RuleTargetFormatter.humanOutboundLabel(for: target, localeStore: localeStore)
        if let group = viewModel.regionGroup(for: target), let rtt = group.fastestRttMs {
            return "\(base) · \(rtt) ms"
        }
        return base
    }
}

/// Reusable grouped Menu items for selecting `auto:<REGION>` / `auto:fastest` / `direct` / `reject` / concrete nodes.
struct RuleOutboundMenuItems: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let currentTarget: String
    var showRttHint: Bool = false
    let onSelect: (String) -> Void

    var body: some View {
        let autoTargets = viewModel.availableAutoPolicyTargets.filter {
            $0.lowercased().hasPrefix("auto:")
        }

        Section(localeStore.ui("rules.target.section_auto")) {
            ForEach(autoTargets, id: \.self) { target in
                let label = showRttHint
                    ? RuleVisuals.outboundMenuTitle(for: target, viewModel: viewModel, localeStore: localeStore)
                    : RuleTargetFormatter.humanOutboundLabel(for: target, localeStore: localeStore)
                menuButton(label: label, target: target)
            }
        }

        Section(localeStore.ui("rules.target.section_builtin")) {
            ForEach(["direct", "reject"], id: \.self) { target in
                let label = RuleTargetFormatter.humanOutboundLabel(for: target, localeStore: localeStore)
                menuButton(label: label, target: target)
            }
        }

        if !viewModel.routableUserNodes.isEmpty {
            Section(localeStore.ui("rules.target.section_nodes")) {
                ForEach(viewModel.routableUserNodes) { node in
                    menuButton(label: node.name, target: node.name)
                }
            }
        }
    }

    private func menuButton(label: String, target: String) -> some View {
        Button {
            onSelect(target)
        } label: {
            if currentTarget.caseInsensitiveCompare(target) == .orderedSame {
                Label(label, systemImage: "checkmark")
            } else {
                Text(label)
            }
        }
    }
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

    var body: some View {
        let title = RuleTargetFormatter.humanRuleTitle(
            for: rule,
            servicePacks: viewModel.servicePacks,
            localeStore: localeStore
        )
        let targetLabel = RuleTargetFormatter.humanOutboundLabel(
            for: rule.outbound,
            localeStore: localeStore
        )

        HStack(spacing: 10) {
            Image(systemName: "line.3.horizontal")
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(palette.textTertiary)
                .frame(width: 12)
                .opacity(isHovered ? 0.85 : 0.22)

            leadingIcon
                .frame(width: 22, height: 22)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(rule.enabled ? palette.textPrimary : palette.textTertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)

                Text(subtitleText)
                    .font(.system(size: 11))
                    .foregroundStyle(palette.textSecondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 8)

            Menu {
                RuleOutboundMenuItems(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    currentTarget: rule.outbound,
                    showRttHint: false
                ) { nextOutbound in
                    Task { await viewModel.updateRuleOutbound(id: rule.id, outbound: nextOutbound) }
                }
            } label: {
                Text(targetLabel)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(capsuleTextColor)
                    .lineLimit(1)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .padding(.horizontal, 9)
            .frame(height: 24)
            .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 12)

            CraftToggleSwitch(
                isOn: rule.enabled,
                activeColor: palette.accent,
                palette: palette,
                compact: true,
                disabled: viewModel.isMutatingRule
            ) { next in
                Task { await viewModel.toggleRule(id: rule.id, enabled: next) }
            }

            Menu {
                ruleActionMenuItems
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(isMenuHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 24, height: 24)
                    .background(
                        isMenuHovered ? palette.rowSelectedFill : .clear,
                        in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                    )
                    .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .help(localeStore.ui("rules.row_actions_help"))
            .opacity(isHovered || isMenuHovered ? 1 : 0)
            .onHover { isMenuHovered = $0 }
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 6)
        .craftBoxSurface(
            fill: rowFill,
            border: isDropTargeted ? palette.accent.opacity(0.75) : .clear,
            radius: 7,
            lineWidth: isDropTargeted ? 1.0 : 0
        )
        .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        .onHover { isHovered = $0 }
        .contextMenu { ruleActionMenuItems }
    }

    @ViewBuilder
    private var ruleActionMenuItems: some View {
        Button {
            viewModel.openEditRuleSheet(rule)
        } label: {
            Label(localeStore.ui("rules.ctx_edit"), systemImage: "pencil")
        }
        .disabled(viewModel.isMutatingRule)

        Button {
            Task { await viewModel.moveRule(id: rule.id, by: -1) }
        } label: {
            Label(localeStore.ui("rules.ctx_move_up"), systemImage: "arrow.up")
        }
        .disabled(isFirst || viewModel.isMutatingRule)

        Button {
            Task { await viewModel.moveRule(id: rule.id, by: 1) }
        } label: {
            Label(localeStore.ui("rules.ctx_move_down"), systemImage: "arrow.down")
        }
        .disabled(isLast || viewModel.isMutatingRule)

        Divider()

        Button(role: .destructive) {
            Task { await viewModel.deleteRule(id: rule.id) }
        } label: {
            Label(localeStore.ui("rules.ctx_delete"), systemImage: "trash")
        }
        .disabled(viewModel.isMutatingRule)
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
                    .frame(width: 18, height: 18))
            }
            return AnyView(symbolBadge("app.fill"))
        case "service_pack":
            return AnyView(symbolBadge(RuleVisuals.serviceSymbol(for: rule.conditionValue)))
        case "api_endpoint":
            return AnyView(symbolBadge("point.3.connected.trianglepath.dotted"))
        case "process_and_target":
            if let proc = rule.process,
               let nsImg = InstalledAppsScanner.icon(forAppIdentifier: proc) {
                return AnyView(Image(nsImage: nsImg)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .frame(width: 18, height: 18))
            }
            return AnyView(symbolBadge("app.badge"))
        case "ip_cidr":
            return AnyView(symbolBadge("network"))
        default:
            return AnyView(symbolBadge("globe"))
        }
    }

    private func symbolBadge(_ systemName: String) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .fill(palette.badgeFill)
                .frame(width: 22, height: 22)
            Image(systemName: systemName)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(palette.textSecondary)
        }
    }

    private var subtitleText: String {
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
