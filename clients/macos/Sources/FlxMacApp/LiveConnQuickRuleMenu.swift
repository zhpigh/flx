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

    return Menu {
        Button {
            flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: "direct") }
        } label: {
            Text(RuleTargetFormatter.humanOutboundLabel(for: "direct", localeStore: localeStore))
        }
        Button {
            flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: "auto:fastest") }
        } label: {
            Text(RuleTargetFormatter.humanOutboundLabel(for: "auto:fastest", localeStore: localeStore))
        }
        if !regionTargets.isEmpty {
            Divider()
            Section(localeStore.ui("rules.target.section_auto")) {
                ForEach(regionTargets, id: \.self) { target in
                    Button {
                        flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: target) }
                    } label: {
                        Text(RuleVisuals.outboundMenuTitle(for: target, viewModel: viewModel, localeStore: localeStore))
                    }
                }
            }
        }
        if !customGroups.isEmpty {
            Divider()
            ForEach(customGroups) { grp in
                Button {
                    flxTask { _ = await viewModel.createRuleFromLiveConnection(target: targetHostPort, outbound: grp.groupId) }
                } label: {
                    Text(grp.name)
                }
            }
        }
    } label: {
        flxHList(spacing: 3, [
            flxIcon("line.3.horizontal.decrease", 9, .medium, isRowHovered ? palette.textPrimary : palette.textSecondary),
            flxText(localeStore.ui("liveconn.set_as_rule"), 10.5, .medium, isRowHovered ? palette.textPrimary : palette.textSecondary).flxLineLimit(1)
        ])
        .flxPad(.horizontal, 7).flxFrame(height: 20)
        .craftBoxSurface(
            fill: isRowHovered ? palette.rowSelectedFill : palette.badgeFill,
            border: palette.badgeBorder,
            radius: 5,
            lineWidth: 0.5
        )
    }
    .flxBorderlessMenu(hiddenIndicator: true)
    .flxFixed(horizontal: true, vertical: true)
    .flxDisabled(viewModel.isMutatingRule)
    .flxOpacity(isRowHovered ? 1.0 : 0.72)
    .flxHelp(localeStore.ui("liveconn.set_as_rule"))
}
