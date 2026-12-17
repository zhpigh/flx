// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Cloud Models, External Assistants, and Collapsed 5-Slot Scene Preferences tabs for `FlxBrainSettingsUI`.
extension FlxBrainSettingsUI {
    @inline(never)
    static func cloudModelsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let activeProv = vm.brainState.activeCloudProvider
        var gridRows: [AnyView] = []
        for start in [0, 3] {
            var cells: [AnyView] = []
            for idx in start..<(start + 3) {
                let pr = cloudPresets[idx]
                let epForTile = cfg.cloudEndpoints.first { $0.provider.lowercased() == pr.0 }
                let maskBadge = epForTile?.accountSlots.first(where: { !$0.label.isEmpty })?.label
                let configured = epForTile != nil
                let selected = activeProv == pr.0
                cells.append(_flxPlainBtn(_bh(8, [
                    brainBrandBadge(pr.2, fallbackSymbol: "globe", boxSize: 26, iconSize: 16, palette: p),
                    _bv(1, [
                        flxText(pr.1, 12, .medium, p.textPrimary).flxLineLimit(1),
                        flxText(configured ? (maskBadge ?? "••••") : loc.ui("brain.cloud.unconfigured"), 10, .regular, p.textTertiary).flxLineLimit(1)
                    ]),
                    flxSpacer(0)
                ]).flxPad(flxEdge(8, 8)).flxFlexFrame(maxWidth: .infinity, alignment: .leading).craftBoxSurface(
                    fill: selected ? p.rowSelectedFill : p.cardSecondary,
                    border: selected ? p.textSecondary.opacity(0.45) : p.hairline,
                    radius: 9, lineWidth: selected ? 1.0 : 0.5
                )) { vm.brainState.activeCloudProvider = pr.0; vm.brainState.cloudNotice = nil; vm.brainState.notifyChange() })
            }
            gridRows.append(_bh(8, cells))
        }
        let customBtn = _flxPlainBtn(_bSurf(_bh(8, [
            flxIcon("globe", 13, .regular, p.textSecondary),
            flxText("+ \(loc.ui("brain.cloud.custom"))", 12, .medium, p.textSecondary), flxSpacer()
        ]).flxPad(flxEdge(12, 8)), p, 9)) {
            vm.brainState.activeCloudProvider = "custom_openai"; vm.brainState.customAddressExpanded = true; vm.brainState.cloudNotice = nil; vm.brainState.notifyChange()
        }
        return _bv(10, [flxVList(spacing: 8, gridRows), customBtn, cloudConfigDrawer(vm: vm, loc: loc, p: p), cloudRouteAndBudgetCard(vm: vm, loc: loc, p: p)])
    }

    @inline(never)
    private static func cloudConfigDrawer(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let ep = st.config.cloudEndpoints.first { $0.provider.lowercased() == st.activeCloudProvider }
        let q = st.cloudSearch.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        var models: [BrainModelEntry] = []
        for m in ep?.models ?? [] where q.isEmpty || m.displayName.lowercased().contains(q) || m.id.lowercased().contains(q) {
            models.append(m)
        }
        if st.sortByFastest && models.count > 1 {
            for i in 1..<models.count {
                var j = i
                while j > 0 && (models[j].ttftMs ?? 1e9) < (models[j - 1].ttftMs ?? 1e9) { models.swapAt(j, j - 1); j -= 1 }
            }
        }
        let presetName = cloudPresets.first(where: { $0.0 == st.activeCloudProvider })?.1 ?? loc.ui("brain.cloud.custom")
        var rows: [AnyView] = [
            _bh(8, [
                brainInputField(loc.ui("brain.cloud.key_placeholder"), text: brainBind(vm, \.cloudKeyInput), secure: true, height: 30, palette: p),
                CraftPrimaryButton(title: loc.ui("brain.cloud.test_fetch"), height: 30, horizontalPadding: 11, fontSize: 11.5, palette: p) {
                    flxTask { await vm.submitCloudBrainTest(provider: st.activeCloudProvider, displayName: presetName) }
                }
            ]),
            _bh(8, [
                flxText(loc.ui("brain.account.auto_switch"), 11.5, .medium, p.textSecondary),
                CraftToggleSwitch(isOn: st.config.quotaFailoverEnabled, activeColor: p.accent, palette: p, compact: true) { vm.setBrainQuotaFailover($0) },
                flxSpacer(),
                _flxPlainBtn(flxText(loc.ui("brain.cloud.advanced_address"), 11, .regular, p.textSecondary)) {
                    vm.brainState.customAddressExpanded.toggle(); vm.brainState.notifyChange()
                }
            ])
        ]
        if st.customAddressExpanded || st.activeCloudProvider == "custom_openai" {
            rows.append(brainInputField("https://", text: brainBind(vm, \.cloudBaseUrlInput), mono: true, height: 28, palette: p))
        }
        if let savedMask = ep?.accountSlots.first(where: { !$0.label.isEmpty })?.label {
            rows.append(_bh(6, [
                CraftStatusDot(color: p.statusGreen, size: 5.5),
                flxText(loc.ui("brain.cloud.key_saved_masked", params: ["mask": savedMask]), 11, .regular, p.textSecondary).flxLineLimit(1)
            ]))
        }
        if let decision = st.lastRouteDecision {
            rows.append(_bh(6, [
                CraftStatusDot(color: decision.blocked ? p.statusAmber : p.statusGreen, size: 5.5),
                flxText(vm.formatBrainRouteDecision(decision), 11, .regular, decision.blocked ? p.statusAmber : p.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            ]))
        }
        if let note = st.cloudNotice, !note.isEmpty {
            rows.append(flxText(note, 11, .regular, p.statusAmber).flxFixed(horizontal: false, vertical: true))
        }
        if !models.isEmpty {
            rows.append(flxDivider(p.hairline))
            rows.append(_bh(8, [
                brainInputField(loc.ui("brain.cloud.search_placeholder"), text: brainBind(vm, \.cloudSearch), height: 26, palette: p),
                CraftBorderedButton(title: loc.ui("brain.cloud.sort_fastest"), height: 26, horizontalPadding: 9, palette: p) {
                    vm.brainState.sortByFastest.toggle(); vm.brainState.notifyChange()
                }
            ]))
            for m in models.prefix(4) { rows.append(cloudModelRow(m, endpointId: ep?.id ?? "", vm: vm, loc: loc, p: p)) }
        }
        return brainBox(_bv(8, rows), p)
    }

    @inline(never)
    private static func cloudModelRow(_ m: BrainModelEntry, endpointId: String, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        if m.deprecated {
            var items: [AnyView] = [
                CraftStatusDot(color: p.statusAmber, size: 6),
                flxText("\(m.displayName) · \(loc.ui("brain.cloud.deprecated"))", 11.5, .medium, p.textPrimary).flxLineLimit(1),
                flxSpacer()
            ]
            if let rep = m.suggestedReplacement {
                items.append(CraftBorderedButton(title: loc.ui("brain.cloud.switch_recommended"), height: 22, horizontalPadding: 8, palette: p) {
                    vm.selectBrainCloudModel(endpointId: endpointId, modelId: rep)
                })
            }
            return _bh(8, items).flxPad(flxEdge(10, 6)).craftBoxSurface(fill: p.statusAmber.opacity(0.10), border: p.statusAmber.opacity(0.30), radius: 7, lineWidth: 0.5)
        }
        var items: [AnyView] = [flxText(m.displayName, 12, .medium, p.textPrimary).flxLineLimit(1)]
        for cap in m.capabilities.prefix(2) { items.append(_bPill(loc.ui("brain.cap.\(cap)"), p)) }
        items.append(flxSpacer(4))
        if let ttft = m.ttftMs, let tps = m.tokPerSec {
            items.append(CraftStatusDot(color: p.statusGreen, size: 5.5))
            items.append(flxText(loc.ui("brain.speed.fmt", params: ["ms": "\(Int(ttft))", "rate": "\(Int(tps))"]), 11, .regular, p.textSecondary, .monospaced))
        }
        return _bh(6, items).flxPad(flxEdge(6, 5))
    }

    @inline(never)
    private static func cloudRouteAndBudgetCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let route = cfg.cloudEndpoints.first?.networkRoute ?? cfg.primaryEndpoint?.networkRoute ?? .followFlxSmart
        let routeIdx = route == .direct ? 1 : (route == .viaFlx ? 2 : 0)
        return brainBox(_bv(10, [
            _bh(8, [
                flxText(loc.ui("brain.cloud.route_label"), 12, .medium, p.textPrimary), flxSpacer(),
                flxSegmented(labels: [loc.ui("brain.route.auto"), loc.ui("brain.route.direct"), loc.ui("brain.route.via_flx")], selected: routeIdx, palette: p, compact: true) {
                    vm.setBrainNetworkRoute(BrainNetworkRoute.all[$0])
                }
            ]),
            _bh(8, [
                flxText(loc.ui("brain.cloud.budget_label"), 12, .medium, p.textPrimary),
                CraftToggleSwitch(isOn: cfg.budgetEnabled, activeColor: p.accent, palette: p, compact: true) { vm.setBrainBudget(enabled: $0, autoDegradeToLocal: cfg.budgetAutoDegradeToLocal) },
                flxSpacer(),
                flxSegmented(labels: [loc.ui("brain.cloud.budget_degrade"), loc.ui("brain.cloud.budget_pause")], selected: cfg.budgetAutoDegradeToLocal ? 0 : 1, palette: p, compact: true) {
                    vm.setBrainBudget(enabled: true, autoDegradeToLocal: $0 == 0)
                }.flxDisabled(!cfg.budgetEnabled).flxOpacity(cfg.budgetEnabled ? 1.0 : 0.45)
            ])
        ]), p)
    }

    @inline(never)
    static func externalAssistantsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let exts = vm.brainState.config.externalAssistants
        if exts.isEmpty {
            return brainBox(flxText(loc.ui("brain.external.empty"), 12, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true).flxFlexFrame(maxWidth: .infinity, alignment: .leading), p, pad: 14)
        }
        let gLabels = [loc.ui("brain.guardrail.qa_only"), loc.ui("brain.guardrail.confirm_local"), loc.ui("brain.guardrail.auto_allowed")]
        var cards: [AnyView] = []
        for ep in exts {
            let gIdx = ep.externalGuardrail == .localConfirmRequired ? 1 : (ep.externalGuardrail == .authorizedAuto ? 2 : 0)
            let gKey = gIdx == 1 ? "confirm_local" : (gIdx == 2 ? "auto_allowed" : "qa_only")
            cards.append(brainBox(_bv(8, [
                _bh(10, [
                    brainBrandBadge(ep.brandIconId, fallbackSymbol: "cpu", palette: p),
                    flxText(ep.displayName, 13, .medium, p.textPrimary).flxLineLimit(1), flxSpacer(6),
                    flxSegmented(labels: gLabels, selected: gIdx, palette: p, compact: true) { vm.setBrainExternalGuardrail(BrainExternalGuardrail.all[$0], endpointId: ep.id) }
                ]),
                flxText(loc.ui("brain.guardrail.\(gKey).desc"), 11, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
            ]), p))
        }
        return flxVList(spacing: 8, cards)
    }

    @inline(never)
    static func scenePreferencesBlock(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let open = vm.brainState.sceneExpanded
        let header = brainDisclosureHeader(loc.ui("brain.scene.collapsed"), open: open, padH: 12, padV: 9, p) {
            vm.brainState.sceneExpanded.toggle(); vm.brainState.notifyChange()
        }
        guard open else { return _bSurf(header, p) }
        let cfg = vm.brainState.config
        var rows: [AnyView] = [header, flxDivider(p.hairline).flxPad(.horizontal, 12)]
        for row in scenarioRows {
            let curId = cfg.scenarioSlots[row.0]
            var ids: [String?] = [nil]
            var curLabel = loc.ui("brain.scene.follow_primary")
            for ep in cfg.endpoints where !row.3 || ep.isLocalOfflineCapable {
                ids.append(ep.id)
                if ep.id == curId { curLabel = ep.displayName }
            }
            let btn = _flxPlainBtn(_bh(6, [
                flxText(curLabel, 11, .regular, p.textPrimary).flxLineLimit(1),
                flxIcon("chevron.up.chevron.down", 9, .medium, p.textSecondary)
            ]).flxPad(.horizontal, 8).flxFrame(height: 26).craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)) {
                vm.setBrainScenarioSlot(row.0, endpointId: ids[((ids.firstIndex(where: { $0 == curId }) ?? 0) + 1) % ids.count])
            }
            rows.append(_bh(10, [
                _bv(1, [
                    flxText(loc.ui(row.1), 12, .medium, p.textPrimary),
                    flxText(loc.ui(row.2), 10.5, .regular, p.textTertiary).flxFixed(horizontal: false, vertical: true)
                ]), flxSpacer(8), btn
            ]).flxPad(flxEdge(12, 6)))
        }
        return _bSurf(_bv(2, rows).flxPad(.bottom, 4), p)
    }
}
