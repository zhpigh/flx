// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Official brand squircle badge (`sovereign-brain-ui.md` §4.2): verbatim `@lobehub/icons-static-svg`
/// mono vector tinted to `#141414` (light) / `#EFEFEF` (dark); SF Symbol fallback only for custom APIs.
@inline(never)
func brainBrandBadge(_ brandId: String?, fallbackSymbol: String = "globe", boxSize: CGFloat = 28, iconSize: CGFloat = 18, palette: FlxCraftPalette) -> AnyView {
    let glyph: AnyView
    if let bid = brandId, let nsImg = SovereignBrandIcons.makeImage(brandId: bid, size: iconSize, isDark: palette.isDark) {
        glyph = Image(nsImage: nsImg).interpolation(.high).resizable().flxFrame(width: iconSize, height: iconSize)
    } else {
        glyph = flxIcon(fallbackSymbol, iconSize * 0.72, .regular, palette.textSecondary)
    }
    return glyph.flxFrame(width: boxSize, height: boxSize).craftBoxSurface(
        fill: palette.isDark ? Color(hex: 0x212121) : Color(hex: 0xF4F4F4),
        border: palette.isDark ? Color.white.opacity(0.08) : Color.black.opacity(0.06),
        radius: 8, lineWidth: 0.75
    )
}

@MainActor @inline(never)
func brainInputField(_ placeholder: String, text: Binding<String>, secure: Bool = false, mono: Bool = false, height: CGFloat = 28, palette: FlxCraftPalette) -> AnyView {
    (secure ? AnyView(SecureField(placeholder, text: text)) : AnyView(TextField(placeholder, text: text)))
        .flxPlainTextField().flxSetFont(flxFont(11.5, .regular, mono ? .monospaced : .default))
        .flxPad(.horizontal, 9).flxFrame(height: height)
        .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
}

@inline(never) func _bv(_ s: CGFloat, _ items: [AnyView]) -> AnyView { flxVList(alignment: .leading, spacing: s, items) }
@inline(never) func _bh(_ s: CGFloat, _ items: [AnyView]) -> AnyView { flxHList(spacing: s, items) }
@inline(never) func _bSurf(_ v: AnyView, _ p: FlxCraftPalette, _ r: CGFloat = 10) -> AnyView {
    v.craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: r, lineWidth: 0.5)
}
@inline(never) func brainBox(_ content: AnyView, _ p: FlxCraftPalette, pad: CGFloat = 12, radius: CGFloat = 10) -> AnyView {
    _bSurf(content.flxPad(pad), p, radius)
}
@MainActor @inline(never) func brainBind(_ vm: AppViewModel, _ kp: ReferenceWritableKeyPath<Wave48BrainState, String>) -> Binding<String> {
    Binding(get: { vm.brainState[keyPath: kp] }, set: { vm.brainState[keyPath: kp] = $0; vm.brainState.notifyChange() })
}
@MainActor @inline(never) func brainDisclosureHeader(_ title: String, open: Bool, padH: CGFloat, padV: CGFloat, _ p: FlxCraftPalette, onTap: @escaping () -> Void) -> AnyView {
    _flxPlainBtn(_bh(6, [
        flxText(title, 11.5, .medium, p.textPrimary), flxSpacer(),
        flxIcon(open ? "chevron.up" : "chevron.down", 10, .medium, p.textSecondary)
    ]).flxPad(flxEdge(padH, padV)).flxShapeRect(), action: onTap)
}
@inline(never) func _bPill(_ text: String, _ p: FlxCraftPalette, h: CGFloat = 18) -> AnyView {
    flxText(text, h > 20 ? 10.5 : 10, .medium, p.textSecondary).flxPad(.horizontal, h > 20 ? 8 : 6).flxFrame(height: h)
        .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
}

/// Zero-struct `@MainActor` builder for six-app unified `Settings -> AI & Models` (`sovereign.brain.v1`).
@MainActor
enum FlxBrainSettingsUI {
    static let cloudPresets: [(String, String, String)] = [
        ("gemini", "Gemini", "gemini"), ("openai", "OpenAI", "openai"), ("qwen", "Qwen", "qwen"),
        ("deepseek", "DeepSeek", "deepseek"), ("doubao", "豆包", "doubao"), ("anthropic", "Anthropic", "anthropic")
    ]
    static let knownLocalTools: [(String, String)] = [
        ("Antigravity", "antigravity"), ("Claude Code", "claudecode"), ("Codex", "codex"),
        ("Gemini CLI", "geminicli"), ("OpenCode", "opencode"), ("Cursor", "cursor"),
        ("Ollama", "ollama"), ("LM Studio", "lmstudio"), ("Apple MLX", "apple")
    ]
    static let scenarioRows: [(String, String, String, Bool)] = [
        ("daily_thinking", "brain.scene.planning", "brain.scene.planning.desc", false),
        ("realtime_live", "brain.scene.realtime", "brain.scene.realtime.desc", false),
        ("fast_translate", "brain.scene.fast", "brain.scene.fast.desc", false),
        ("vision_gui", "brain.scene.vision", "brain.scene.vision.desc", false),
        ("privacy_local", "brain.scene.offline", "brain.scene.offline.desc", true)
    ]

    @inline(never)
    static func settingsSection(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        let cfg = st.config
        let headerSub: String
        if !cfg.isColdStart, let primary = cfg.primaryEndpoint {
            headerSub = "\(primary.displayName) · \(localeStore.ui("brain.thinking.\(cfg.reasoningEffort.rawValue)"))"
        } else {
            headerSub = localeStore.ui("brain.empty.title")
        }

        var parts: [AnyView] = [topSummaryCard(vm: viewModel, loc: localeStore, p: palette)]
        if cfg.isColdStart || (cfg.primaryEndpoint?.supportsReasoning ?? true) {
            let all = BrainReasoningEffort.all
            var effortLabels: [String] = []
            for e in all { effortLabels.append(localeStore.ui("brain.thinking.\(e.rawValue)")) }
            parts.append(_bh(10, [
                flxText(localeStore.ui("brain.thinking.label"), 12, .medium, palette.textPrimary), flxSpacer(8),
                flxSegmented(labels: effortLabels, selected: all.firstIndex(of: cfg.reasoningEffort) ?? 0, palette: palette, compact: true) {
                    viewModel.setBrainReasoningEffort(all[$0])
                }
            ]).flxPad(.horizontal, 2))
        }
        parts.append(flxSegmented(
            labels: [localeStore.ui("brain.tabs.local"), localeStore.ui("brain.tabs.cloud"), localeStore.ui("brain.tabs.external")],
            selected: st.activeTab, palette: palette, equalWidth: true
        ) { viewModel.brainState.activeTab = $0; viewModel.brainState.notifyChange() })
        parts.append(st.activeTab == 0 ? localToolsTab(vm: viewModel, loc: localeStore, p: palette)
            : (st.activeTab == 1 ? cloudModelsTab(vm: viewModel, loc: localeStore, p: palette) : externalAssistantsTab(vm: viewModel, loc: localeStore, p: palette)))
        parts.append(scenePreferencesBlock(vm: viewModel, loc: localeStore, p: palette))

        return _bv(10, [
            _bh(8, [
                flxIcon("sparkles", 12, .medium, palette.textSecondary),
                flxText(localeStore.ui("brain.nav.title"), 11.5, .medium, palette.textSecondary),
                flxSpacer(),
                flxText(headerSub, 11, .regular, palette.textTertiary).flxLineLimit(1)
            ]).flxPad(.horizontal, 4),
            _bv(12, parts).flxPad(14).craftElevatedCard(palette: palette, cornerRadius: 12)
        ])
    }

    @inline(never)
    private static func topSummaryCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        if cfg.isColdStart {
            return brainBox(_bv(10, [
                flxText(loc.ui("brain.empty.title"), 13.5, .semibold, p.textPrimary),
                flxText(loc.ui("brain.empty.subtitle"), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
                _bh(8, [
                    CraftPrimaryButton(title: loc.ui("brain.empty.install_local"), height: 30, horizontalPadding: 12, fontSize: 12, palette: p) { vm.brainState.activeTab = 0; vm.reloadBrainConfig() },
                    CraftBorderedButton(title: loc.ui("brain.empty.borrow_lease"), height: 30, horizontalPadding: 12, palette: p) { vm.openBrainShareModal() }
                ])
            ]).flxFlexFrame(maxWidth: .infinity, alignment: .leading), p, pad: 14)
        }
        let pri = cfg.primaryEndpoint
        return _bSurf(_bh(12, [
            brainBrandBadge(pri?.brandIconId, fallbackSymbol: "sparkles", boxSize: 32, iconSize: 20, palette: p),
            _bv(2, [
                flxText("\(loc.ui("brain.primary.badge")) · \(pri?.displayName ?? "")", 13.5, .semibold, p.textPrimary).flxLineLimit(1),
                _bh(6, [CraftStatusDot(color: p.statusGreen, size: 6), flxText(loc.ui("brain.primary.ready_shared"), 11, .regular, p.textSecondary).flxLineLimit(1)])
            ]),
            flxSpacer(8),
            CraftBorderedButton(title: loc.ui("brain.share.action"), height: 28, horizontalPadding: 10, palette: p) { vm.openBrainShareModal(endpointId: pri?.id) }
        ]).flxPad(flxEdge(14, 12)), p)
    }

    @inline(never)
    private static func localToolsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let ready = vm.brainState.config.readyLocalTools
        var readyBrands: Set<String> = []
        var readyRows: [AnyView] = []
        var localModels: [BrainModelEntry] = []
        for ep in ready {
            readyBrands.insert(ep.brandIconId ?? ep.provider.lowercased())
            readyRows.append(localToolRow(ep, vm: vm, loc: loc, p: p))
            if ep.isLocalOfflineCapable { localModels.append(contentsOf: ep.models) }
        }
        var uninstalled: [(String, String)] = []
        for t in knownLocalTools where !readyBrands.contains(t.1) { uninstalled.append(t) }

        var blocks: [AnyView] = []
        if !readyRows.isEmpty { blocks.append(_bv(6, readyRows)) }
        if !localModels.isEmpty {
            var mRows: [AnyView] = []
            for m in localModels.prefix(4) {
                mRows.append(_bh(8, [flxText(m.displayName, 12, .medium, p.textPrimary).flxLineLimit(1), flxSpacer(), flxText(loc.ui("brain.cap.local"), 10.5, .regular, p.textTertiary)]).flxPad(flxEdge(12, 7)))
            }
            blocks.append(_bv(6, [
                _bh(6, [flxText(loc.ui("brain.local.models_title"), 11.5, .medium, p.textSecondary), flxSpacer(), _flxPlainBtn(flxIcon("arrow.clockwise", 11, .regular, p.textSecondary)) { vm.reloadBrainConfig() }]),
                _bSurf(flxVList(spacing: 0, mRows), p, 9)
            ]))
        }
        let open = vm.brainState.uninstalledExpanded
        let hdr = brainDisclosureHeader(loc.ui("brain.local.uninstalled_header", params: ["count": "\(uninstalled.count)"]), open: open, padH: 10, padV: 8, p) {
            vm.brainState.uninstalledExpanded.toggle(); vm.brainState.notifyChange()
        }
        if open {
            var uRows: [AnyView] = [hdr, flxDivider(p.hairline).flxPad(.horizontal, 10)]
            for t in uninstalled {
                uRows.append(_bh(10, [brainBrandBadge(t.1, fallbackSymbol: "terminal", boxSize: 24, iconSize: 15, palette: p).flxOpacity(0.55), flxText(t.0, 12, .medium, p.textSecondary), flxSpacer()]).flxPad(flxEdge(10, 5)))
            }
            blocks.append(_bSurf(_bv(2, uRows).flxPad(.bottom, 6), p, 9))
        } else { blocks.append(_bSurf(hdr, p, 9)) }
        return _bv(10, blocks)
    }

    @inline(never)
    private static func localToolRow(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let isPri = cfg.primaryEndpoint?.id == ep.id
        let expanded = vm.brainState.expandedToolId == ep.id
        let subText = ep.isLocalOfflineCapable ? loc.ui("brain.local.models_count", params: ["count": "\(ep.models.count)"]) : loc.ui("brain.local.logged_in")
        let priAction: AnyView = isPri ? _bPill(loc.ui("brain.primary.badge"), p, h: 22)
            : CraftBorderedButton(title: loc.ui("brain.primary.set"), height: 26, horizontalPadding: 9, palette: p) { vm.setBrainPrimary(ep.id) }
        let rowHeader = _bh(10, [
            brainBrandBadge(ep.brandIconId, fallbackSymbol: "terminal", palette: p),
            _bv(2, [
                flxText(ep.displayName, 13, .medium, p.textPrimary).flxLineLimit(1),
                _bh(5, [CraftStatusDot(color: p.statusGreen, size: 5.5), flxText(subText, 11, .regular, p.textSecondary).flxLineLimit(1)])
            ]),
            flxSpacer(6), priAction,
            _flxPlainBtn(flxIcon("square.and.arrow.up", 12, .regular, p.textSecondary).flxFrame(width: 24, height: 24)) { vm.openBrainShareModal(endpointId: ep.id) },
            _flxPlainBtn(flxIcon(expanded ? "chevron.down" : "chevron.right", 10.5, .medium, p.textTertiary).flxFrame(width: 20, height: 24)) {
                vm.brainState.expandedToolId = expanded ? nil : ep.id; vm.brainState.notifyChange()
            }
        ]).flxPad(flxEdge(12, 10))
        guard expanded else { return _bSurf(rowHeader, p) }
        var rows: [AnyView] = [
            rowHeader, flxDivider(p.hairline).flxPad(.horizontal, 12),
            _bh(8, [
                flxText(loc.ui("brain.account.auto_switch"), 11.5, .medium, p.textSecondary), flxSpacer(),
                CraftToggleSwitch(isOn: cfg.quotaFailoverEnabled, activeColor: p.accent, palette: p, compact: true) { vm.setBrainQuotaFailover($0) }
            ]).flxPad(flxEdge(12, 8))
        ]
        for slot in ep.accountSlots {
            var sItems: [AnyView] = [
                CraftStatusDot(color: slot.state == "active" ? p.statusGreen : (slot.state == "cooldown" ? p.statusAmber : p.textTertiary), size: 6),
                flxText(slot.label, 12, .medium, p.textPrimary),
                flxText(loc.ui(slot.state == "active" ? "brain.account.active" : "brain.account.standby"), 11, .regular, p.textSecondary),
                flxSpacer()
            ]
            if slot.state != "active" {
                sItems.append(CraftBorderedButton(title: loc.ui("brain.local.switch_account"), height: 22, horizontalPadding: 8, palette: p) { vm.switchBrainAccountSlot(endpointId: ep.id, slotId: slot.slotId) })
            }
            rows.append(_bh(8, sItems).flxPad(flxEdge(12, 6)))
        }
        return _bSurf(_bv(0, rows), p)
    }
}
