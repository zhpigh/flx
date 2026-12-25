// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Tab 1 (`Local Tools`) for `FlxBrainSettingsUI`:
/// Live rows for installed/ready Harness CLIs & local engines (Antigravity / Claude / Codex / Gemini /
/// OpenCode / Cursor / Ollama / LM Studio / Apple MLX; strictly excludes Orca/External Assistants).
extension FlxBrainSettingsUI {
    @inline(never)
    static func localToolsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let locals = cfg.configuredLocalTools
        var readyBrands: Set<String> = []
        for ep in locals {
            readyBrands.insert((ep.brandIconId ?? ep.provider).lowercased())
            readyBrands.insert(_flxLow(ep.provider))
        }
        var uninstalled: [(String, String)] = []
        for t in knownLocalTools where !readyBrands.contains(t.1) {
            uninstalled.append(t)
        }

        var blocks: [AnyView] = []
        if locals.isEmpty {
            blocks.append(
                _bh(10, [
                    p.u(loc, _Uk.brain_local_empty, _fs(24, 0, 22, 2)),
                    flxSpacer(6),
                    p.ubt(loc, _Uk.brain_scan_local_tools, nil, _bf(26, 10, 24, false, false)) { await vm.scanLocalBrainTools() }
                ]).flxCard(p, 14, 14)
            )
        } else {
            var rows: [AnyView] = []
            for (idx, ep) in locals.enumerated() {
                if idx > 0 { rows.append(p.div().flxPadH(12)) }
                rows.append(localToolLiveRow(ep, vm: vm, loc: loc, p: p))
            }
            blocks.append(flxVC(0, rows).flxCard(p))
        }

        if !uninstalled.isEmpty {
            blocks.append(uninstalledLocalDisclosure(uninstalled, vm: vm, loc: loc, p: p))
        }
        return _bv(10, blocks)
    }

    @inline(never)
    static func endpointLiveRowShell(
        _ ep: BrainEndpointEntry, title: String, fallbackSymbol: String,
        subItems: [AnyView], drawer: () -> AnyView,
        vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette
    ) -> AnyView {
        let isPri = vm.brainState.config.primaryEndpoint?.id == ep.id
        let expanded = vm.brainState.expandedToolId == ep.id
        let isProbing = vm.brainState.probingEndpointIds.contains(ep.id)
        var titleItems: [AnyView] = [flxText(title, 13.5, .medium, ep.enabled ? p.textPrimary : p.textTertiary).flxLineLimit(1)]
        if !ep.enabled { titleItems.append(_bPill(loc.ui(_Uk.brain_action_disabled_badge), p, h: 17)) }
        let priControl: AnyView = isPri
            ? _bPill(loc.ui(_Uk.brain_primary_badge), p, h: 24)
            : p.ub(loc, _Uk.brain_primary_set, nil, _bf(26, 9, 24, false, !ep.enabled)) {
                vm.setBrainPrimary(ep.id)
            }
        let header = _bh(8, [
            brainBrandBadge(ep.brandIconId, fallbackSymbol: fallbackSymbol, boxSize: 28, iconSize: 18, palette: p)
                .flxOpacity(ep.enabled ? 1.0 : 0.45),
            _bv(2, [_bh(6, titleItems), _bh(4, subItems)]),
            flxSpacer(4),
            priControl,
            p.bt(loc.ui(isProbing ? "brain.action.probing" : "brain.action.probe"), nil, _bf(26, 8, 24, false, isProbing || !ep.enabled)) { await vm.probeBrainEndpointSpeed(endpointId: ep.id) },
            brainEndpointMoreMenu(ep, isPrimary: isPri, vm: vm, loc: loc, p: p),
            _flxPlainBtn(p.ic(expanded ? "chevron.down" : "chevron.right", _fs(21, 1, 23)).flxFrame(width: 22, height: 26)) {
                vm.brainState.expandedToolId = expanded ? nil : ep.id; vm.brainState.notifyChange()
            }
        ]).flxPad(12, 10)
        var sections: [AnyView] = [header]
        if vm.brainState.pendingDeleteEndpointId == ep.id {
            sections.append(brainPendingDeleteBar(ep, vm: vm, loc: loc, p: p).flxPad(12, 6))
        }
        if expanded {
            sections.append(p.div().flxPadH(12))
            sections.append(drawer())
        }
        return _bv(0, sections)
    }

    @inline(never)
    private static func localToolLiveRow(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let selMod = ep.selectedModel
        let speedStr = BrainSpeedFormatter.formatSpeed(ttftMs: selMod?.ttftMs, tokPerSec: selMod?.tokPerSec, localeStore: loc)
        let modelPart: String = selMod?.displayName
            ?? ((ep.selectedModelId?.isEmpty == false) ? ep.selectedModelId : nil)
            ?? ((ep.isLocalOfflineCapable && !ep.models.isEmpty) ? loc.ui(_Uk.brain_local_models_count, "count", "\(ep.models.count)") : loc.ui(_Uk.brain_local_logged_in))
        let subItems: [AnyView] = [
            p.t(modelPart, _fs(22, 0, 22, 1)),
            p.t("·", _fs(22, 0, 23)),
            p.n(speedStr, _fs(22, 0, 22, 1))
        ]
        return endpointLiveRowShell(
            ep, title: cleanBrandName(ep.displayName, provider: ep.provider),
            fallbackSymbol: "terminal", subItems: subItems,
            drawer: { localToolExpandedDrawer(ep, vm: vm, loc: loc, p: p) },
            vm: vm, loc: loc, p: p
        )
    }

    @inline(never)
    private static func localToolExpandedDrawer(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let currentModelLabel = ep.selectedModel?.displayName ?? ep.selectedModelId ?? loc.ui(_Uk.brain_action_select_model)
        let menuItems: [BrainMenuEntry] = ep.models.isEmpty
            ? [BrainMenuEntry(loc.ui(_Uk.brain_action_edit)) { vm.beginEditingBrainEndpoint(ep.id) }]
            : ep.models.map { mod in BrainMenuEntry(mod.displayName) { vm.selectBrainModel(endpointId: ep.id, modelId: mod.id) } }
        let modelMenu = brainDropdownMenu(title: currentModelLabel, items: menuItems, height: 26, fullWidth: false, palette: p)

        var items: [AnyView] = [
            _bh(8, [
                p.u(loc, _Uk.brain_local_model_label, _fs(23, 1, 22)),
                flxSpacer(4),
                modelMenu,
                p.ub(loc, _Uk.brain_action_edit, nil, _bf(26, 9, 24, false, false)) {
                    vm.beginEditingBrainEndpoint(ep.id)
                }
            ]),
            p.div(),
            accountSlotsSection(ep, isCloud: false, quotaFailover: cfg.quotaFailoverEnabled, vm: vm, loc: loc, p: p)
        ]
        if let stKey = BrainSpeedFormatter.statusCopyKey(for: ep.selectedModel?.benchStatus) {
            let speed = BrainSpeedFormatter.formatSpeed(ttftMs: ep.selectedModel?.ttftMs, tokPerSec: ep.selectedModel?.tokPerSec, localeStore: loc)
            items.insert(
                _bh(6, [
                    CraftStatusDot(color: brainBenchDotColor(ep.selectedModel?.benchStatus, palette: p), size: 6),
                    p.u(loc, stKey, _fs(22, 1, 22)),
                    p.t("·", _fs(22, 0, 23)),
                    p.n(speed, _fs(22, 0, 22))
                ]),
                at: 1
            )
        }
        return _bv(8, items).flxPad(14, 10).craftBg(p.cardSecondary.opacity(0.6), radius: 0)
    }

    @inline(never)
    static func accountSlotsSection(
        _ ep: BrainEndpointEntry,
        isCloud: Bool,
        quotaFailover: Bool,
        vm: AppViewModel,
        loc: GlobalLocaleStore,
        p: FlxCraftPalette
    ) -> AnyView {
        let addingHere = vm.brainState.newSlotEndpointId == ep.id
        var rows: [AnyView] = [
            _bh(8, [
                p.u(loc, _Uk.brain_account_auto_switch, _fs(23, 1, 22)),
                CraftToggleSwitch(isOn: quotaFailover, activeColor: p.accent, palette: p, compact: true) {
                    vm.setBrainQuotaFailover($0)
                },
                flxSpacer(4),
                p.b(loc.ui(isCloud ? "brain.account.add_backup_key" : "brain.account.add"), nil, _bf(24, 8, 24, false, false)) {
                    vm.brainState.newSlotEndpointId = addingHere ? nil : ep.id
                    vm.brainState.newSlotLabelInput = ""
                    vm.brainState.newSlotSecretInput = ""
                    vm.brainState.notifyChange()
                }
            ])
        ]
        if addingHere {
            var inputRow: [AnyView] = [
                brainInputField(loc.ui(_Uk.brain_account_label_placeholder), text: brainBind(vm, \.newSlotLabelInput), height: 26, palette: p)
            ]
            if isCloud {
                inputRow.append(brainInputField(loc.ui(_Uk.brain_cloud_key_placeholder), text: brainBind(vm, \.newSlotSecretInput), secure: true, height: 26, palette: p))
            }
            inputRow.append(p.upb(loc, _Uk.brain_action_save, nil, _bf(26, 10, 23, false, false)) {
                _ = vm.addBrainAccountSlot(
                    endpointId: ep.id,
                    label: vm.brainState.newSlotLabelInput,
                    secret: isCloud ? vm.brainState.newSlotSecretInput : nil
                )
            })
            rows.append(_bh(6, inputRow))
        }
        for slot in ep.accountSlots {
            let dotColor: Color = slot.state == "active" ? p.statusGreen : (slot.state == "cooldown" ? p.statusAmber : p.textTertiary)
            let stateText: String = {
                if slot.state == "active" { return loc.ui(_Uk.brain_account_active) }
                if slot.state == "cooldown" {
                    let t = BrainSpeedFormatter.formatCooldownTime(untilEpochMs: slot.cooldownUntilMs)
                    return loc.ui(_Uk.brain_account_cooldown, "time", t.isEmpty ? "—" : t)
                }
                return loc.ui(_Uk.brain_account_standby)
            }()
            var sItems: [AnyView] = [
                CraftStatusDot(color: dotColor),
                p.t(slot.label, _fs(23, 1, 21, 1)),
                p.t(stateText, _fs(22, 0, 22, 1)),
                flxSpacer(4)
            ]
            if slot.state != "active" {
                sItems.append(p.ub(loc, _Uk.brain_local_switch_account, nil, _bf(22, 8, 24, false, false)) {
                    vm.switchBrainAccountSlot(endpointId: ep.id, slotId: slot.slotId)
                })
            }
            if ep.accountSlots.count > 1 {
                sItems.append(p.ub(loc, _Uk.brain_account_remove, nil, _bf(22, 7, 24, true, false)) {
                    vm.removeBrainAccountSlot(endpointId: ep.id, slotId: slot.slotId)
                })
            }
            rows.append(_bh(6, sItems).flxPad(4, 3))
        }
        return _bv(6, rows)
    }

    @inline(never)
    private static func uninstalledLocalDisclosure(_ items: [(String, String)], vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let open = vm.brainState.uninstalledExpanded
        let hdr = brainDisclosureHeader(
            loc.ui(_Uk.brain_local_uninstalled_header, "count", "\(items.count)"),
            open: open, padH: 14, padV: 10, p
        ) {
            vm.brainState.uninstalledExpanded.toggle(); vm.brainState.notifyChange()
        }
        guard open else { return hdr.flxCard(p) }
        var rows: [AnyView] = [hdr, p.div().flxPadH(12)]
        for t in items {
            rows.append(_bh(10, [
                brainBrandBadge(t.1, fallbackSymbol: "terminal", boxSize: 24, iconSize: 15, palette: p).flxOpacity(0.5),
                p.t(t.0, _fs(24, 1, 22)),
                flxSpacer()
            ]).flxPad(14, 5))
        }
        return _bv(2, rows).flxPad(.bottom, 6).flxCard(p)
    }
}
#endif
