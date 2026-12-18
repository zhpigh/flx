// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Restrained monochrome "Set as Rule" menu button for a `LiveConnectionsSheetView` row
/// (What-You-See-Is-What-You-Rule: 1-click Direct / Auto Fastest / Region Group rule creation).
@MainActor @inline(never)
func LiveConnQuickRuleMenuButton(
    targetHostPort: String,
    isRowHovered: Bool,
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let cleanHost = RuleTargetFormatter.liveConnectionRuleHost(from: targetHostPort)
    guard !cleanHost.isEmpty else { return AnyView(EmptyView()) }

    let regionTargets = viewModel.availableAutoPolicyTargets.filter {
        let low = $0.lowercased()
        return low.hasPrefix("auto:") && low != "auto:fastest" && low != "auto:any"
    }
    let customGroups = viewModel.wave3031.outboundGroups.filter(\.enabled)

    var items: [FlxMenuItem] = [
        .item(RuleTargetFormatter.humanOutboundLabel(for: "direct", localeStore: localeStore)) {
            flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: "direct") }
        },
        .item(RuleTargetFormatter.humanOutboundLabel(for: "auto:fastest", localeStore: localeStore)) {
            flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: "auto:fastest") }
        }
    ]
    if !regionTargets.isEmpty {
        items.append(.divider)
        for target in regionTargets {
            items.append(.item(RuleVisuals.outboundMenuTitle(for: target, viewModel: viewModel, localeStore: localeStore)) {
                flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: target) }
            })
        }
    }
    if !customGroups.isEmpty {
        items.append(.divider)
        for grp in customGroups {
            items.append(.item(grp.name) {
                flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: grp.groupId) }
            })
        }
    }

    return flxMenu(items, label: flxHList(spacing: 3, [
        flxIcon("line.3.horizontal.decrease", 9, .medium, isRowHovered ? palette.textPrimary : palette.textSecondary),
        flxUi(localeStore, "liveconn.set_as_rule", 10.5, .medium, isRowHovered ? palette.textPrimary : palette.textSecondary).flxLineLimit(1)
    ])
    .flxPadH(7).flxFrame(height: 20)
    .craftBoxSurface(
        fill: isRowHovered ? palette.rowSelectedFill : palette.badgeFill,
        border: palette.badgeBorder, radius: 5, lineWidth: 0.5
    ), fixed: true)
    .flxDisabled(viewModel.isMutatingRule)
    .flxOpacity(isRowHovered ? 1.0 : 0.72)
    .flxHelp(localeStore.ui("liveconn.set_as_rule"))
}
