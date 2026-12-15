// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Shared helper for service pack SF Symbols and outbound menu rendering across
/// `RulesTabView` and `AddRuleSheetView`.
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

        if !viewModel.userNodes.isEmpty {
            Section(localeStore.ui("rules.target.section_nodes")) {
                ForEach(viewModel.userNodes) { node in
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

/// Crisp 2-column row for a single persistent zero-regex routing rule.
struct RuleRowView: View {
    let rule: UserRuleView
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isHovered: Bool = false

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
            leadingIcon
                .frame(width: 22, height: 22)

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(rule.enabled ? palette.textPrimary : palette.textTertiary)
                    .lineLimit(1)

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
            .background(palette.badgeFill, in: Capsule())
            .overlay {
                Capsule()
                    .strokeBorder(palette.badgeBorder, lineWidth: 0.5)
            }

            CraftToggleSwitch(
                isOn: rule.enabled,
                activeColor: palette.accent,
                palette: palette,
                compact: true,
                disabled: viewModel.isMutatingRule
            ) { next in
                Task { await viewModel.toggleRule(id: rule.id, enabled: next) }
            }

            Button {
                Task { await viewModel.deleteRule(id: rule.id) }
            } label: {
                Image(systemName: "trash")
                    .font(.system(size: 11.5))
                    .foregroundStyle(isHovered ? palette.statusRed : palette.textTertiary)
                    .frame(width: 24, height: 24)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help(localeStore.ui("rules.delete_help"))
            .disabled(viewModel.isMutatingRule)
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 4)
        .background(
            isHovered ? palette.rowHoverFill : .clear,
            in: RoundedRectangle(cornerRadius: 7, style: .continuous)
        )
        .onHover { isHovered = $0 }
    }

    @ViewBuilder
    private var leadingIcon: some View {
        switch rule.conditionType.lowercased() {
        case "app_process":
            if let nsImg = InstalledAppsScanner.icon(forAppIdentifier: rule.conditionValue) {
                Image(nsImage: nsImg)
                    .resizable()
                    .interpolation(.high)
                    .aspectRatio(contentMode: .fit)
                    .frame(width: 18, height: 18)
            } else {
                symbolBadge("app.fill")
            }
        case "service_pack":
            symbolBadge(RuleVisuals.serviceSymbol(for: rule.conditionValue))
        case "ip_cidr":
            symbolBadge("network")
        default:
            symbolBadge("globe")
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
