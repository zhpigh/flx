// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Tab 3 (`External Assistants` — Orca / OpenClaw / MCP / A2A strictly isolated here)
/// and Block 4 (`Scene Preferences` — default-collapsed 5-slot disclosure with local-only privacy_local).
extension FlxBrainSettingsUI {
    @inline(never)
    static func externalAssistantsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let exts = vm.brainState.config.externalAssistants
        var blocks: [AnyView] = [
            _bh(8, [
                p.ic("shield", _fs(24, 1, 22)),
                p.u(loc, _Uk.brain_external_isolated_hint, _fs(23, 0, 22))
                    .flxWrap()
            ]).flxPad(12, 8).flxBox(p, 4, 6, 9)
        ]

        if exts.isEmpty {
            blocks.append(
                _bh(10, [
                    p.u(loc, _Uk.brain_external_empty, _fs(24, 0, 22))
                        .flxWrap(),
                    flxSpacer(6),
                    p.b("+ \(loc.ui(_Uk.brain_external_add_title))", nil, _bf(26, 10, 24, false, false)) {
                        vm.openAddBrainModal(category: 1)
                    }
                ]).flxCard(p, 14, 14)
            )
            return _bv(10, blocks)
        }

        let gLabels = [
            loc.ui(_Uk.brain_guardrail_qa_only),
            loc.ui(_Uk.brain_guardrail_confirm_local),
            loc.ui(_Uk.brain_guardrail_auto_allowed)
        ]
        var cards: [AnyView] = []
        for (idx, ep) in exts.enumerated() {
            if idx > 0 { cards.append(p.div().flxPadH(12)) }
            let gIdx = ep.externalGuardrail == .localConfirmRequired ? 1 : (ep.externalGuardrail == .authorizedAuto ? 2 : 0)
            let gKey = gIdx == 1 ? "confirm_local" : (gIdx == 2 ? "auto_allowed" : "qa_only")
            var nameItems: [AnyView] = [
                flxText(ep.displayName, 13, .medium, ep.enabled ? p.textPrimary : p.textTertiary).flxLineLimit(1)
            ]
            if !ep.enabled { nameItems.append(_bPill(loc.ui(_Uk.brain_action_disabled_badge), p, h: 17)) }

            var rowParts: [AnyView] = [
                _bh(8, [
                    brainBrandBadge(ep.brandIconId, fallbackSymbol: "cpu", boxSize: 28, iconSize: 18, palette: p)
                        .flxOpacity(ep.enabled ? 1.0 : 0.45),
                    _bh(6, nameItems),
                    flxSpacer(4),
                    flxSegmented(labels: gLabels, selected: gIdx, palette: p, compact: true) {
                        vm.setBrainExternalGuardrail(BrainExternalGuardrail.all[$0], endpointId: ep.id)
                    },
                    brainEndpointMoreMenu(ep, isPrimary: false, vm: vm, loc: loc, p: p)
                ]),
                p.t(loc.ui("brain.guardrail.\(gKey).desc"), _fs(22, 0, 22))
                    .flxWrap()
            ]
            if vm.brainState.pendingDeleteEndpointId == ep.id {
                rowParts.append(brainPendingDeleteBar(ep, vm: vm, loc: loc, p: p))
            }
            cards.append(_bv(8, rowParts).flxPad(12))
        }
        blocks.append(flxVC(0, cards).flxCard(p))
        return _bv(10, blocks)
    }

    // MARK: - Block 4: Default-Collapsed 5-Slot Scene Preferences

    @inline(never)
    static func scenePreferencesBlock(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let open = vm.brainState.sceneExpanded
        let header = brainDisclosureHeader(loc.ui(_Uk.brain_scene_collapsed), open: open, padH: 14, padV: 10, p) {
            vm.brainState.sceneExpanded.toggle(); vm.brainState.notifyChange()
        }
        guard open else { return header.flxCard(p) }

        let cfg = vm.brainState.config
        var rows: [AnyView] = [header, p.div().flxPadH(12)]
        for (slotKey, titleKey, descKey, localOnly) in scenarioRows {
            let curId = cfg.scenarioSlots[slotKey]
            let candidates: [BrainEndpointEntry] = cfg.endpoints.filter { ep in
                guard ep.effectiveKind != .externalAgent else { return false }
                return localOnly ? ep.isLocalOfflineCapable : true
            }
            let curLabel: String = {
                if let cid = curId, let ep = candidates.first(where: { $0.id == cid }) {
                    return cleanBrandName(ep.displayName, provider: ep.provider)
                }
                return loc.ui(_Uk.brain_scene_follow_primary)
            }()
            var pickerItems: [BrainMenuEntry] = [
                BrainMenuEntry(loc.ui(_Uk.brain_scene_follow_primary)) { vm.setBrainScenarioSlot(slotKey, endpointId: nil) }
            ]
            for ep in candidates {
                pickerItems.append(BrainMenuEntry(cleanBrandName(ep.displayName, provider: ep.provider)) {
                    vm.setBrainScenarioSlot(slotKey, endpointId: ep.id)
                })
            }
            let picker = brainDropdownMenu(title: curLabel, items: pickerItems, height: 26, fullWidth: false, palette: p)
            rows.append(_bh(10, [
                _bv(1, [
                    p.u(loc, titleKey, _fs(24, 1, 21)),
                    p.u(loc, descKey, _fs(21, 0, 23, 2))
                ]),
                flxSpacer(8),
                picker
            ]).flxPad(14, 7))
        }
        return _bv(2, rows).flxPad(.bottom, 6).flxCard(p)
    }
}
#endif
