// SPDX-License-Identifier: Apache-2.0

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
                flxIcon("shield", 12, .medium, p.textSecondary),
                flxText(loc.ui("brain.external.isolated_hint"), 11.5, .regular, p.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            ]).flxPad(flxEdge(12, 8)).craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 9, lineWidth: 0.5)
        ]

        if exts.isEmpty {
            blocks.append(
                _bh(10, [
                    flxText(loc.ui("brain.external.empty"), 12, .regular, p.textSecondary)
                        .flxFixed(horizontal: false, vertical: true),
                    flxSpacer(6),
                    CraftBorderedButton(title: "+ \(loc.ui("brain.external.add_title"))", height: 26, horizontalPadding: 10, palette: p) {
                        vm.openAddBrainModal(category: 1)
                    }
                ]).flxPad(14).craftElevatedCard(palette: p, cornerRadius: 12)
            )
            return _bv(10, blocks)
        }

        let gLabels = [
            loc.ui("brain.guardrail.qa_only"),
            loc.ui("brain.guardrail.confirm_local"),
            loc.ui("brain.guardrail.auto_allowed")
        ]
        var cards: [AnyView] = []
        for (idx, ep) in exts.enumerated() {
            if idx > 0 { cards.append(flxDivider(p.hairline).flxPad(.horizontal, 12)) }
            let gIdx = ep.externalGuardrail == .localConfirmRequired ? 1 : (ep.externalGuardrail == .authorizedAuto ? 2 : 0)
            let gKey = gIdx == 1 ? "confirm_local" : (gIdx == 2 ? "auto_allowed" : "qa_only")
            var nameItems: [AnyView] = [
                flxText(ep.displayName, 13, .medium, ep.enabled ? p.textPrimary : p.textTertiary).flxLineLimit(1)
            ]
            if !ep.enabled { nameItems.append(_bPill(loc.ui("brain.action.disabled_badge"), p, h: 17)) }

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
                flxText(loc.ui("brain.guardrail.\(gKey).desc"), 11, .regular, p.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            ]
            if vm.brainState.pendingDeleteEndpointId == ep.id {
                rowParts.append(brainPendingDeleteBar(ep, vm: vm, loc: loc, p: p))
            }
            cards.append(_bv(8, rowParts).flxPad(12))
        }
        blocks.append(flxVList(spacing: 0, cards).craftElevatedCard(palette: p, cornerRadius: 12))
        return _bv(10, blocks)
    }

    // MARK: - Block 4: Default-Collapsed 5-Slot Scene Preferences

    @inline(never)
    static func scenePreferencesBlock(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let open = vm.brainState.sceneExpanded
        let header = brainDisclosureHeader(loc.ui("brain.scene.collapsed"), open: open, padH: 14, padV: 10, p) {
            vm.brainState.sceneExpanded.toggle(); vm.brainState.notifyChange()
        }
        guard open else { return header.craftElevatedCard(palette: p, cornerRadius: 12) }

        let cfg = vm.brainState.config
        var rows: [AnyView] = [header, flxDivider(p.hairline).flxPad(.horizontal, 12)]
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
                return loc.ui("brain.scene.follow_primary")
            }()
            let picker = AnyView(
                Menu {
                    Button(loc.ui("brain.scene.follow_primary")) {
                        vm.setBrainScenarioSlot(slotKey, endpointId: nil)
                    }
                    if !candidates.isEmpty { Divider() }
                    ForEach(candidates, id: \.id) { ep in
                        Button(cleanBrandName(ep.displayName, provider: ep.provider)) {
                            vm.setBrainScenarioSlot(slotKey, endpointId: ep.id)
                        }
                    }
                } label: {
                    _bh(6, [
                        flxText(curLabel, 11.5, .regular, p.textPrimary).flxLineLimit(1),
                        flxIcon("chevron.up.chevron.down", 9, .medium, p.textSecondary)
                    ]).flxPad(.horizontal, 9).flxFrame(height: 26)
                        .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
            )
            rows.append(_bh(10, [
                _bv(1, [
                    flxText(loc.ui(titleKey), 12, .medium, p.textPrimary),
                    flxText(loc.ui(descKey), 10.5, .regular, p.textTertiary).flxFixed(horizontal: false, vertical: true)
                ]),
                flxSpacer(8),
                picker
            ]).flxPad(flxEdge(14, 7)))
        }
        return _bv(2, rows).flxPad(.bottom, 6).craftElevatedCard(palette: p, cornerRadius: 12)
    }
}
