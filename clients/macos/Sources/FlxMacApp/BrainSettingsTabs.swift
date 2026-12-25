// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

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
                if idx > 0 { rows.append(p.div().flxPadH(12)) }
                rows.append(cloudEndpointLiveRow(ep, vm: vm, loc: loc, p: p))
            }
            blocks.append(flxVC(0, rows).flxCard(p))
        }

        blocks.append(cloudPresetsQuickGrid(vm: vm, loc: loc, p: p))
        blocks.append(cloudRouteAndBudgetCard(vm: vm, loc: loc, p: p))
        return _bv(10, blocks)
    }

    @inline(never)
    private static func cloudEndpointLiveRow(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let selMod = ep.selectedModel
        let modelLabel = selMod?.displayName ?? ep.selectedModelId ?? loc.ui(_Uk.brain_action_select_model)
        let maskHint = ep.accountSlots.first(where: { !$0.label.isEmpty })?.label
        let speedStr = BrainSpeedFormatter.formatSpeed(ttftMs: selMod?.ttftMs, tokPerSec: selMod?.tokPerSec, localeStore: loc)
        var subItems: [AnyView] = [p.t(modelLabel, _fs(22, 0, 22, 1))]
        if let mask = maskHint {
            subItems.append(p.t("·", _fs(22, 0, 23)))
            subItems.append(p.n(mask, _fs(22, 0, 23, 1)))
        }
        subItems.append(p.t("·", _fs(22, 0, 23)))
        subItems.append(p.n(speedStr, _fs(22, 0, 22, 1)))
        return endpointLiveRowShell(
            ep, title: ep.displayName, fallbackSymbol: "globe", subItems: subItems,
            drawer: { cloudExpandedDrawer(ep, vm: vm, loc: loc, p: p) },
            vm: vm, loc: loc, p: p
        )
    }

    @inline(never)
    private static func cloudExpandedDrawer(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let q = _flxTrimLow(st.cloudSearch)
        var models = ep.models.filter { q.isEmpty || _flxLow($0.displayName).contains(q) || _flxLow($0.id).contains(q) }
        if st.sortByFastest && models.count > 1 {
            models.sort { ($0.ttftMs ?? 1e9) < ($1.ttftMs ?? 1e9) }
        }
        let routeIdx = ep.networkRoute == .direct ? 1 : (ep.networkRoute == .viaFlx ? 2 : 0)

        var rows: [AnyView] = [
            _bh(8, [
                brainInputField(loc.ui(_Uk.brain_cloud_search_placeholder), text: brainBind(vm, \.cloudSearch), height: 26, palette: p),
                p.ub(loc, _Uk.brain_cloud_sort_fastest, nil, _bf(26, 8, 24, false, false)) {
                    vm.brainState.sortByFastest.toggle(); vm.brainState.notifyChange()
                },
                p.ubt(loc, _Uk.brain_cloud_speed_test, nil, _bf(26, 8, 24, false, false)) { await vm.probeBrainEndpointSpeed(endpointId: ep.id, modelId: ep.selectedModelId) }
            ])
        ]
        for m in models.prefix(6) {
            rows.append(cloudModelRow(m, selected: ep.selectedModelId == m.id, endpointId: ep.id, vm: vm, loc: loc, p: p))
        }
        rows.append(p.div())
        rows.append(accountSlotsSection(ep, isCloud: true, quotaFailover: st.config.quotaFailoverEnabled, vm: vm, loc: loc, p: p))
        rows.append(p.div())
        rows.append(_bh(8, [
            p.u(loc, _Uk.brain_cloud_route_label, _fs(23, 1, 22)),
            flxSpacer(4),
            flxSegmented(
                labels: [loc.ui(_Uk.brain_route_auto), loc.ui(_Uk.brain_route_direct), loc.ui(_Uk.brain_route_via_flx)],
                selected: routeIdx, palette: p, compact: true
            ) { vm.setBrainNetworkRoute(BrainNetworkRoute.all[$0], endpointId: ep.id) }
        ]))
        return _bv(8, rows).flxPad(14, 10).craftBg(p.cardSecondary.opacity(0.6), radius: 0)
    }

    @inline(never)
    private static func cloudModelRow(_ m: BrainModelEntry, selected: Bool, endpointId: String, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        if m.deprecated {
            var items: [AnyView] = [
                p.dot(29),
                p.t("\(m.displayName) · \(loc.ui(_Uk.brain_cloud_deprecated))", _fs(23, 1, 21, 1)),
                flxSpacer()
            ]
            if let rep = m.suggestedReplacement {
                items.append(p.ub(loc, _Uk.brain_cloud_switch_recommended, nil, _bf(22, 8, 24, false, false)) {
                    vm.selectBrainModel(endpointId: endpointId, modelId: rep)
                })
            }
            return _bh(8, items).flxPad(10, 6).craftBoxSurface(fill: p.statusAmber.opacity(0.10), border: p.statusAmber.opacity(0.30), radius: 7, lineWidth: 0.5)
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
            items.append(p.u(loc, sk, _fs(21, 0, 22, 1)))
        }
        items.append(p.n(speedText, _fs(22, 0, 22, 1)))
        return _flxPlainBtn(
            _bh(6, items).flxPad(8, 5).craftBoxSurface(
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
            p.u(loc, _Uk.brain_cloud_presets_header, _fs(23, 1, 22))
        ]
        for start in [0, 3] {
            var cells: [AnyView] = []
            for idx in start..<(start + 3) {
                let pr = presets[idx]
                let epForTile = cfg.cloudEndpoints.first { _flxLow($0.provider) == pr.0 }
                let maskBadge = epForTile?.accountSlots.first(where: { !$0.label.isEmpty })?.label
                let configured = epForTile != nil
                cells.append(_flxPlainBtn(_bh(8, [
                    brainBrandBadge(pr.2, fallbackSymbol: "globe", boxSize: 26, iconSize: 16, palette: p),
                    _bv(1, [
                        p.t(pr.1, _fs(24, 1, 21, 1)),
                        p.t(configured ? (maskBadge ?? loc.ui(_Uk.brain_expose_ready)) : loc.ui(_Uk.brain_cloud_unconfigured), _fs(20, 0, 23, 1))
                    ]),
                    flxSpacer(0)
                ]).flxPad(8, 8).flxFillWLead().flxBox(p, 4, 6, 8)) { vm.openAddBrainModal(provider: pr.0, category: 0) })
            }
            gridRows.append(_bh(8, cells))
        }
        gridRows.append(_flxPlainBtn(_bSurf(_bh(8, [
            p.ic("globe", _fs(26, 0, 22)),
            p.t("+ \(loc.ui(_Uk.brain_cloud_custom))", _fs(24, 1, 22)), flxSpacer()
        ]).flxPad(10, 7), p, 8)) {
            vm.openAddBrainModal(provider: "custom_openai", category: 0)
        })
        return _bv(8, gridRows).flxCard(p, 12, 12)
    }

    @inline(never)
    private static func cloudRouteAndBudgetCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let route = cfg.cloudEndpoints.first?.networkRoute ?? cfg.primaryEndpoint?.networkRoute ?? .followFlxSmart
        let routeIdx = route == .direct ? 1 : (route == .viaFlx ? 2 : 0)
        var rows: [AnyView] = [
            _bh(8, [
                p.u(loc, _Uk.brain_cloud_route_label, _fs(24, 1, 21)), flxSpacer(),
                flxSegmented(labels: [loc.ui(_Uk.brain_route_auto), loc.ui(_Uk.brain_route_direct), loc.ui(_Uk.brain_route_via_flx)], selected: routeIdx, palette: p, compact: true) {
                    vm.setBrainNetworkRoute(BrainNetworkRoute.all[$0])
                }
            ]),
            _bh(8, [
                p.u(loc, _Uk.brain_cloud_budget_label, _fs(24, 1, 21)),
                CraftToggleSwitch(isOn: cfg.budgetEnabled, activeColor: p.accent, palette: p, compact: true) {
                    vm.setBrainBudget(enabled: $0, autoDegradeToLocal: cfg.budgetAutoDegradeToLocal)
                },
                flxSpacer(),
                flxSegmented(labels: [loc.ui(_Uk.brain_cloud_budget_degrade), loc.ui(_Uk.brain_cloud_budget_pause)], selected: cfg.budgetAutoDegradeToLocal ? 0 : 1, palette: p, compact: true) {
                    vm.setBrainBudget(enabled: true, autoDegradeToLocal: $0 == 0)
                }.flxDisabled(!cfg.budgetEnabled).flxOpacity(cfg.budgetEnabled ? 1.0 : 0.45)
            ])
        ]
        if let decision = vm.brainState.lastRouteDecision {
            rows.append(_bh(6, [
                CraftStatusDot(color: decision.blocked ? p.statusAmber : p.statusGreen, size: 5.5),
                flxText(vm.formatBrainRouteDecision(decision), 11, .regular, decision.blocked ? p.statusAmber : p.textSecondary)
                    .flxWrap()
            ]))
        }
        return _bv(10, rows).flxCard(p, 12, 12)
    }
}
#endif
