// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Tab 2 (`Cloud Models`) for `FlxBrainSettingsUI`:
/// Configured cloud endpoints (live rows with model selector/search/sort-fastest/speedtest/multi-key failover),
/// 6 built-in provider presets + Custom OpenAI-Compatible quick-add grid, and network/budget guardrails.
extension FlxBrainSettingsUI {
    @inline(never)
    static func cloudModelsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let clouds = cfg.cloudEndpoints
        var blocks: [AnyView] = []

        if !clouds.isEmpty {
            var rows: [AnyView] = []
            for (idx, ep) in clouds.enumerated() {
                if idx > 0 { rows.append(flxDivider(p.hairline).flxPad(.horizontal, 12)) }
                rows.append(cloudEndpointLiveRow(ep, vm: vm, loc: loc, p: p))
            }
            blocks.append(flxVList(spacing: 0, rows).craftElevatedCard(palette: p, cornerRadius: 12))
        }

        blocks.append(cloudPresetsQuickGrid(vm: vm, loc: loc, p: p))
        blocks.append(cloudRouteAndBudgetCard(vm: vm, loc: loc, p: p))
        return _bv(10, blocks)
    }

    @inline(never)
    private static func cloudEndpointLiveRow(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let isPri = cfg.primaryEndpoint?.id == ep.id
        let expanded = vm.brainState.expandedToolId == ep.id
        let isProbing = vm.brainState.probingEndpointIds.contains(ep.id)
        let selMod = ep.selectedModel
        let modelLabel = selMod?.displayName ?? ep.selectedModelId ?? loc.ui("brain.action.select_model")
        let maskHint = ep.accountSlots.first(where: { !$0.label.isEmpty })?.label
        let speedStr = BrainSpeedFormatter.formatSpeed(ttftMs: selMod?.ttftMs, tokPerSec: selMod?.tokPerSec, localeStore: loc)

        var titleItems: [AnyView] = [flxText(ep.displayName, 13.5, .medium, ep.enabled ? p.textPrimary : p.textTertiary).flxLineLimit(1)]
        if !ep.enabled { titleItems.append(_bPill(loc.ui("brain.action.disabled_badge"), p, h: 17)) }

        var subItems: [AnyView] = [flxText(modelLabel, 11, .regular, p.textSecondary).flxLineLimit(1)]
        if let mask = maskHint {
            subItems.append(flxText("·", 11, .regular, p.textTertiary))
            subItems.append(flxNumericText(mask, 11, .regular, p.textTertiary).flxLineLimit(1))
        }
        subItems.append(flxText("·", 11, .regular, p.textTertiary))
        subItems.append(flxNumericText(speedStr, 11, .regular, p.textSecondary).flxLineLimit(1))

        let priControl: AnyView = isPri
            ? _bPill(loc.ui("brain.primary.badge"), p, h: 24)
            : CraftBorderedButton(title: loc.ui("brain.primary.set"), height: 26, horizontalPadding: 9, palette: p, disabled: !ep.enabled) {
                vm.setBrainPrimary(ep.id)
            }

        let header = _bh(8, [
            brainBrandBadge(ep.brandIconId, fallbackSymbol: "globe", boxSize: 28, iconSize: 18, palette: p)
                .flxOpacity(ep.enabled ? 1.0 : 0.45),
            _bv(2, [_bh(6, titleItems), _bh(4, subItems)]),
            flxSpacer(4),
            priControl,
            CraftBorderedButton(
                title: loc.ui(isProbing ? "brain.action.probing" : "brain.action.probe"),
                height: 26, horizontalPadding: 8, palette: p, disabled: isProbing || !ep.enabled
            ) { flxTask { await vm.probeBrainEndpointSpeed(endpointId: ep.id) } },
            brainEndpointMoreMenu(ep, isPrimary: isPri, vm: vm, loc: loc, p: p),
            _flxPlainBtn(flxIcon(expanded ? "chevron.down" : "chevron.right", 10.5, .medium, p.textTertiary).flxFrame(width: 22, height: 26)) {
                vm.brainState.expandedToolId = expanded ? nil : ep.id; vm.brainState.notifyChange()
            }
        ]).flxPad(flxEdge(12, 10))

        var sections: [AnyView] = [header]
        if vm.brainState.pendingDeleteEndpointId == ep.id {
            sections.append(brainPendingDeleteBar(ep, vm: vm, loc: loc, p: p).flxPad(flxEdge(12, 6)))
        }
        if expanded {
            sections.append(flxDivider(p.hairline).flxPad(.horizontal, 12))
            sections.append(cloudExpandedDrawer(ep, vm: vm, loc: loc, p: p))
        }
        return _bv(0, sections)
    }

    @inline(never)
    private static func cloudExpandedDrawer(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let q = st.cloudSearch.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        var models = ep.models.filter { q.isEmpty || $0.displayName.lowercased().contains(q) || $0.id.lowercased().contains(q) }
        if st.sortByFastest && models.count > 1 {
            models.sort { ($0.ttftMs ?? 1e9) < ($1.ttftMs ?? 1e9) }
        }
        let routeIdx = ep.networkRoute == .direct ? 1 : (ep.networkRoute == .viaFlx ? 2 : 0)

        var rows: [AnyView] = [
            _bh(8, [
                brainInputField(loc.ui("brain.cloud.search_placeholder"), text: brainBind(vm, \.cloudSearch), height: 26, palette: p),
                CraftBorderedButton(title: loc.ui("brain.cloud.sort_fastest"), height: 26, horizontalPadding: 8, palette: p) {
                    vm.brainState.sortByFastest.toggle(); vm.brainState.notifyChange()
                },
                CraftBorderedButton(title: loc.ui("brain.cloud.speed_test"), height: 26, horizontalPadding: 8, palette: p) {
                    flxTask { await vm.probeBrainEndpointSpeed(endpointId: ep.id, modelId: ep.selectedModelId) }
                }
            ])
        ]
        for m in models.prefix(6) {
            rows.append(cloudModelRow(m, selected: ep.selectedModelId == m.id, endpointId: ep.id, vm: vm, loc: loc, p: p))
        }
        rows.append(flxDivider(p.hairline))
        rows.append(accountSlotsSection(ep, isCloud: true, quotaFailover: st.config.quotaFailoverEnabled, vm: vm, loc: loc, p: p))
        rows.append(flxDivider(p.hairline))
        rows.append(_bh(8, [
            flxText(loc.ui("brain.cloud.route_label"), 11.5, .medium, p.textSecondary),
            flxSpacer(4),
            flxSegmented(
                labels: [loc.ui("brain.route.auto"), loc.ui("brain.route.direct"), loc.ui("brain.route.via_flx")],
                selected: routeIdx, palette: p, compact: true
            ) { vm.setBrainNetworkRoute(BrainNetworkRoute.all[$0], endpointId: ep.id) }
        ]))
        return _bv(8, rows).flxPad(flxEdge(14, 10)).craftBg(p.cardSecondary.opacity(0.6), radius: 0)
    }

    @inline(never)
    private static func cloudModelRow(_ m: BrainModelEntry, selected: Bool, endpointId: String, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        if m.deprecated {
            var items: [AnyView] = [
                CraftStatusDot(color: p.statusAmber, size: 6),
                flxText("\(m.displayName) · \(loc.ui("brain.cloud.deprecated"))", 11.5, .medium, p.textPrimary).flxLineLimit(1),
                flxSpacer()
            ]
            if let rep = m.suggestedReplacement {
                items.append(CraftBorderedButton(title: loc.ui("brain.cloud.switch_recommended"), height: 22, horizontalPadding: 8, palette: p) {
                    vm.selectBrainModel(endpointId: endpointId, modelId: rep)
                })
            }
            return _bh(8, items).flxPad(flxEdge(10, 6)).craftBoxSurface(fill: p.statusAmber.opacity(0.10), border: p.statusAmber.opacity(0.30), radius: 7, lineWidth: 0.5)
        }
        let speedText = BrainSpeedFormatter.formatSpeed(ttftMs: m.ttftMs, tokPerSec: m.tokPerSec, localeStore: loc)
        let statusKey = BrainSpeedFormatter.statusCopyKey(for: m.benchStatus)
        var items: [AnyView] = [
            flxIcon(selected ? "checkmark.circle.fill" : "circle", 12, .medium, selected ? p.textPrimary : p.textTertiary),
            flxText(m.displayName, 12, selected ? .semibold : .regular, p.textPrimary).flxLineLimit(1)
        ]
        for cap in m.capabilities.prefix(2) { items.append(_bPill(loc.ui("brain.cap.\(cap)"), p, h: 17)) }
        items.append(flxSpacer(4))
        if let sk = statusKey {
            items.append(CraftStatusDot(color: brainBenchDotColor(m.benchStatus, palette: p), size: 5.5))
            items.append(flxText(loc.ui(sk), 10.5, .regular, p.textSecondary).flxLineLimit(1))
        }
        items.append(flxNumericText(speedText, 11, .regular, p.textSecondary).flxLineLimit(1))
        return _flxPlainBtn(
            _bh(6, items).flxPad(flxEdge(8, 5)).craftBoxSurface(
                fill: selected ? p.rowSelectedFill : .clear,
                border: selected ? p.hairline : .clear,
                radius: 7, lineWidth: 0.5
            )
        ) { vm.selectBrainModel(endpointId: endpointId, modelId: m.id) }
    }

    @inline(never)
    private static func cloudPresetsQuickGrid(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let presets = cloudPresets(loc: loc)
        var gridRows: [AnyView] = [
            flxText(loc.ui("brain.cloud.presets_header"), 11.5, .medium, p.textSecondary)
        ]
        for start in [0, 3] {
            var cells: [AnyView] = []
            for idx in start..<(start + 3) {
                let pr = presets[idx]
                let epForTile = cfg.cloudEndpoints.first { $0.provider.lowercased() == pr.0 }
                let maskBadge = epForTile?.accountSlots.first(where: { !$0.label.isEmpty })?.label
                let configured = epForTile != nil
                cells.append(_flxPlainBtn(_bh(8, [
                    brainBrandBadge(pr.2, fallbackSymbol: "globe", boxSize: 26, iconSize: 16, palette: p),
                    _bv(1, [
                        flxText(pr.1, 12, .medium, p.textPrimary).flxLineLimit(1),
                        flxText(configured ? (maskBadge ?? loc.ui("brain.expose.ready")) : loc.ui("brain.cloud.unconfigured"), 10, .regular, p.textTertiary).flxLineLimit(1)
                    ]),
                    flxSpacer(0)
                ]).flxPad(flxEdge(8, 8)).flxFlexFrame(maxWidth: .infinity, alignment: .leading).craftBoxSurface(
                    fill: p.cardSecondary, border: p.hairline, radius: 8, lineWidth: 0.5
                )) { vm.openAddBrainModal(provider: pr.0, category: 0) })
            }
            gridRows.append(_bh(8, cells))
        }
        gridRows.append(_flxPlainBtn(_bSurf(_bh(8, [
            flxIcon("globe", 13, .regular, p.textSecondary),
            flxText("+ \(loc.ui("brain.cloud.custom"))", 12, .medium, p.textSecondary), flxSpacer()
        ]).flxPad(flxEdge(10, 7)), p, 8)) {
            vm.openAddBrainModal(provider: "custom_openai", category: 0)
        })
        return _bv(8, gridRows).flxPad(12).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    @inline(never)
    private static func cloudRouteAndBudgetCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let route = cfg.cloudEndpoints.first?.networkRoute ?? cfg.primaryEndpoint?.networkRoute ?? .followFlxSmart
        let routeIdx = route == .direct ? 1 : (route == .viaFlx ? 2 : 0)
        var rows: [AnyView] = [
            _bh(8, [
                flxText(loc.ui("brain.cloud.route_label"), 12, .medium, p.textPrimary), flxSpacer(),
                flxSegmented(labels: [loc.ui("brain.route.auto"), loc.ui("brain.route.direct"), loc.ui("brain.route.via_flx")], selected: routeIdx, palette: p, compact: true) {
                    vm.setBrainNetworkRoute(BrainNetworkRoute.all[$0])
                }
            ]),
            _bh(8, [
                flxText(loc.ui("brain.cloud.budget_label"), 12, .medium, p.textPrimary),
                CraftToggleSwitch(isOn: cfg.budgetEnabled, activeColor: p.accent, palette: p, compact: true) {
                    vm.setBrainBudget(enabled: $0, autoDegradeToLocal: cfg.budgetAutoDegradeToLocal)
                },
                flxSpacer(),
                flxSegmented(labels: [loc.ui("brain.cloud.budget_degrade"), loc.ui("brain.cloud.budget_pause")], selected: cfg.budgetAutoDegradeToLocal ? 0 : 1, palette: p, compact: true) {
                    vm.setBrainBudget(enabled: true, autoDegradeToLocal: $0 == 0)
                }.flxDisabled(!cfg.budgetEnabled).flxOpacity(cfg.budgetEnabled ? 1.0 : 0.45)
            ])
        ]
        if let decision = vm.brainState.lastRouteDecision {
            rows.append(_bh(6, [
                CraftStatusDot(color: decision.blocked ? p.statusAmber : p.statusGreen, size: 5.5),
                flxText(vm.formatBrainRouteDecision(decision), 11, .regular, decision.blocked ? p.statusAmber : p.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            ]))
        }
        return _bv(10, rows).flxPad(12).craftElevatedCard(palette: p, cornerRadius: 12)
    }
}
