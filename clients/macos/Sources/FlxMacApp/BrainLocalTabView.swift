// SPDX-License-Identifier: Apache-2.0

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
            readyBrands.insert(ep.provider.lowercased())
        }
        var uninstalled: [(String, String)] = []
        for t in knownLocalTools where !readyBrands.contains(t.1) {
            uninstalled.append(t)
        }

        var blocks: [AnyView] = []
        if locals.isEmpty {
            blocks.append(
                _bh(10, [
                    flxText(loc.ui("brain.local.empty"), 12, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
                    flxSpacer(6),
                    CraftBorderedButton(title: loc.ui("brain.scan_local_tools"), height: 26, horizontalPadding: 10, palette: p) {
                        flxTask { await vm.scanLocalBrainTools() }
                    }
                ]).flxPad(14).craftElevatedCard(palette: p, cornerRadius: 12)
            )
        } else {
            var rows: [AnyView] = []
            for (idx, ep) in locals.enumerated() {
                if idx > 0 { rows.append(flxDivider(p.hairline).flxPad(.horizontal, 12)) }
                rows.append(localToolLiveRow(ep, vm: vm, loc: loc, p: p))
            }
            blocks.append(flxVList(spacing: 0, rows).craftElevatedCard(palette: p, cornerRadius: 12))
        }

        if !uninstalled.isEmpty {
            blocks.append(uninstalledLocalDisclosure(uninstalled, vm: vm, loc: loc, p: p))
        }
        return _bv(10, blocks)
    }

    @inline(never)
    private static func localToolLiveRow(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let isPri = cfg.primaryEndpoint?.id == ep.id
        let expanded = vm.brainState.expandedToolId == ep.id
        let isProbing = vm.brainState.probingEndpointIds.contains(ep.id)
        let title = cleanBrandName(ep.displayName, provider: ep.provider)
        let selMod = ep.selectedModel
        let speedStr = BrainSpeedFormatter.formatSpeed(ttftMs: selMod?.ttftMs, tokPerSec: selMod?.tokPerSec, localeStore: loc)
        let modelPart: String = {
            if let m = selMod { return m.displayName }
            if let mid = ep.selectedModelId, !mid.isEmpty { return mid }
            if ep.isLocalOfflineCapable && !ep.models.isEmpty {
                return loc.ui("brain.local.models_count", params: ["count": "\(ep.models.count)"])
            }
            return loc.ui("brain.local.logged_in")
        }()

        var titleItems: [AnyView] = [flxText(title, 13.5, .medium, ep.enabled ? p.textPrimary : p.textTertiary).flxLineLimit(1)]
        if !ep.enabled { titleItems.append(_bPill(loc.ui("brain.action.disabled_badge"), p, h: 17)) }

        let priControl: AnyView = isPri
            ? _bPill(loc.ui("brain.primary.badge"), p, h: 24)
            : CraftBorderedButton(title: loc.ui("brain.primary.set"), height: 26, horizontalPadding: 9, palette: p, disabled: !ep.enabled) {
                vm.setBrainPrimary(ep.id)
            }

        let header = _bh(8, [
            brainBrandBadge(ep.brandIconId, fallbackSymbol: "terminal", boxSize: 28, iconSize: 18, palette: p)
                .flxOpacity(ep.enabled ? 1.0 : 0.45),
            _bv(2, [
                _bh(6, titleItems),
                _bh(5, [
                    flxText(modelPart, 11, .regular, p.textSecondary).flxLineLimit(1),
                    flxText("·", 11, .regular, p.textTertiary),
                    flxNumericText(speedStr, 11, .regular, p.textSecondary).flxLineLimit(1)
                ])
            ]),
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
            sections.append(localToolExpandedDrawer(ep, vm: vm, loc: loc, p: p))
        }
        return _bv(0, sections)
    }

    @inline(never)
    private static func localToolExpandedDrawer(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let currentModelLabel = ep.selectedModel?.displayName ?? ep.selectedModelId ?? loc.ui("brain.action.select_model")
        let modelMenu = AnyView(
            Menu {
                ForEach(ep.models, id: \.id) { mod in
                    Button(mod.displayName) { vm.selectBrainModel(endpointId: ep.id, modelId: mod.id) }
                }
                if ep.models.isEmpty {
                    Button(loc.ui("brain.action.edit")) { vm.beginEditingBrainEndpoint(ep.id) }
                }
            } label: {
                _bh(6, [
                    flxText(currentModelLabel, 11.5, .medium, p.textPrimary).flxLineLimit(1),
                    flxIcon("chevron.up.chevron.down", 9, .medium, p.textSecondary)
                ]).flxPad(.horizontal, 9).flxFrame(height: 26)
                    .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
        )

        var items: [AnyView] = [
            _bh(8, [
                flxText(loc.ui("brain.local.model_label"), 11.5, .medium, p.textSecondary),
                flxSpacer(4),
                modelMenu,
                CraftBorderedButton(title: loc.ui("brain.action.edit"), height: 26, horizontalPadding: 9, palette: p) {
                    vm.beginEditingBrainEndpoint(ep.id)
                }
            ]),
            flxDivider(p.hairline),
            accountSlotsSection(ep, isCloud: false, quotaFailover: cfg.quotaFailoverEnabled, vm: vm, loc: loc, p: p)
        ]
        if let stKey = BrainSpeedFormatter.statusCopyKey(for: ep.selectedModel?.benchStatus) {
            let speed = BrainSpeedFormatter.formatSpeed(ttftMs: ep.selectedModel?.ttftMs, tokPerSec: ep.selectedModel?.tokPerSec, localeStore: loc)
            items.insert(
                _bh(6, [
                    CraftStatusDot(color: brainBenchDotColor(ep.selectedModel?.benchStatus, palette: p), size: 6),
                    flxText(loc.ui(stKey), 11, .medium, p.textSecondary),
                    flxText("·", 11, .regular, p.textTertiary),
                    flxNumericText(speed, 11, .regular, p.textSecondary)
                ]),
                at: 1
            )
        }
        return _bv(8, items).flxPad(flxEdge(14, 10)).craftBg(p.cardSecondary.opacity(0.6), radius: 0)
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
                flxText(loc.ui("brain.account.auto_switch"), 11.5, .medium, p.textSecondary),
                CraftToggleSwitch(isOn: quotaFailover, activeColor: p.accent, palette: p, compact: true) {
                    vm.setBrainQuotaFailover($0)
                },
                flxSpacer(4),
                CraftBorderedButton(
                    title: loc.ui(isCloud ? "brain.account.add_backup_key" : "brain.account.add"),
                    height: 24, horizontalPadding: 8, palette: p
                ) {
                    vm.brainState.newSlotEndpointId = addingHere ? nil : ep.id
                    vm.brainState.newSlotLabelInput = ""
                    vm.brainState.newSlotSecretInput = ""
                    vm.brainState.notifyChange()
                }
            ])
        ]
        if addingHere {
            var inputRow: [AnyView] = [
                brainInputField(loc.ui("brain.account.label_placeholder"), text: brainBind(vm, \.newSlotLabelInput), height: 26, palette: p)
            ]
            if isCloud {
                inputRow.append(brainInputField(loc.ui("brain.cloud.key_placeholder"), text: brainBind(vm, \.newSlotSecretInput), secure: true, height: 26, palette: p))
            }
            inputRow.append(CraftPrimaryButton(title: loc.ui("brain.action.save"), height: 26, horizontalPadding: 10, fontSize: 11.5, palette: p) {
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
                if slot.state == "active" { return loc.ui("brain.account.active") }
                if slot.state == "cooldown" {
                    let t = BrainSpeedFormatter.formatCooldownTime(untilEpochMs: slot.cooldownUntilMs)
                    return loc.ui("brain.account.cooldown", params: ["time": t.isEmpty ? "—" : t])
                }
                return loc.ui("brain.account.standby")
            }()
            var sItems: [AnyView] = [
                CraftStatusDot(color: dotColor, size: 6),
                flxText(slot.label, 11.5, .medium, p.textPrimary).flxLineLimit(1),
                flxText(stateText, 11, .regular, p.textSecondary).flxLineLimit(1),
                flxSpacer(4)
            ]
            if slot.state != "active" {
                sItems.append(CraftBorderedButton(title: loc.ui("brain.local.switch_account"), height: 22, horizontalPadding: 8, palette: p) {
                    vm.switchBrainAccountSlot(endpointId: ep.id, slotId: slot.slotId)
                })
            }
            if ep.accountSlots.count > 1 {
                sItems.append(CraftBorderedButton(title: loc.ui("brain.account.remove"), destructive: true, height: 22, horizontalPadding: 7, palette: p) {
                    vm.removeBrainAccountSlot(endpointId: ep.id, slotId: slot.slotId)
                })
            }
            rows.append(_bh(6, sItems).flxPad(flxEdge(4, 3)))
        }
        return _bv(6, rows)
    }

    @inline(never)
    private static func uninstalledLocalDisclosure(_ items: [(String, String)], vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let open = vm.brainState.uninstalledExpanded
        let hdr = brainDisclosureHeader(
            loc.ui("brain.local.uninstalled_header", params: ["count": "\(items.count)"]),
            open: open, padH: 14, padV: 10, p
        ) {
            vm.brainState.uninstalledExpanded.toggle(); vm.brainState.notifyChange()
        }
        guard open else { return hdr.craftElevatedCard(palette: p, cornerRadius: 12) }
        var rows: [AnyView] = [hdr, flxDivider(p.hairline).flxPad(.horizontal, 12)]
        for t in items {
            rows.append(_bh(10, [
                brainBrandBadge(t.1, fallbackSymbol: "terminal", boxSize: 24, iconSize: 15, palette: p).flxOpacity(0.5),
                flxText(t.0, 12, .medium, p.textSecondary),
                flxSpacer()
            ]).flxPad(flxEdge(14, 5)))
        }
        return _bv(2, rows).flxPad(.bottom, 6).craftElevatedCard(palette: p, cornerRadius: 12)
    }
}
