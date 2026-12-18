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

/// Slimmed `@MainActor` builder for `Settings -> AI & Models` (`sovereign.brain.v1`):
/// - Defaults to showing ONLY ready/configured models & local tools (zero "unconfigured/not installed" noise)
/// - Collapses all unconfigured providers/tools into a clean `+ Add Model` drawer
/// - Includes bottom `External Capabilities (MCP / CLI)` card with 1-click copy and on-demand JSON viewer.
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
        var modelParts: [AnyView] = [topSummaryCard(vm: viewModel, loc: localeStore, p: palette)]

        if !cfg.isColdStart {
            if cfg.primaryEndpoint?.supportsReasoning ?? true {
                let all = BrainReasoningEffort.all
                modelParts.append(_bh(10, [
                    flxText(localeStore.ui("brain.thinking.label"), 12, .medium, palette.textPrimary), flxSpacer(8),
                    flxSegmented(labels: all.map { localeStore.ui("brain.thinking.\($0.rawValue)") }, selected: all.firstIndex(of: cfg.reasoningEffort) ?? 0, palette: palette, compact: true) {
                        viewModel.setBrainReasoningEffort(all[$0])
                    }
                ]).flxPad(.horizontal, 2))
            }
            modelParts.append(configuredEndpointsBlock(vm: viewModel, loc: localeStore, p: palette))
            modelParts.append(scenePreferencesBlock(vm: viewModel, loc: localeStore, p: palette))
        }

        modelParts.append(addModelActionRow(vm: viewModel, loc: localeStore, p: palette))
        if st.addModelExpanded {
            modelParts.append(addModelDrawer(vm: viewModel, loc: localeStore, p: palette))
        }

        return _bv(14, [
            _bv(12, modelParts).flxPad(14).craftElevatedCard(palette: palette, cornerRadius: 12),
            externalCapabilitiesCard(vm: viewModel, loc: localeStore, p: palette)
        ])
    }

    @inline(never)
    private static func topSummaryCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        if cfg.isColdStart {
            return brainBox(_bv(6, [
                flxText(loc.ui("brain.empty.calm_title"), 13.5, .semibold, p.textPrimary),
                flxText(loc.ui("brain.empty.calm_subtitle"), 12, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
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
    private static func configuredEndpointsBlock(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        var rows: [AnyView] = []
        for ep in cfg.readyLocalTools { rows.append(localToolRow(ep, vm: vm, loc: loc, p: p)) }
        for ep in cfg.cloudEndpoints {
            let isPri = cfg.primaryEndpoint?.id == ep.id
            let maskBadge = ep.accountSlots.first(where: { !$0.label.isEmpty })?.label ?? "••••"
            let priAction: AnyView = isPri ? _bPill(loc.ui("brain.primary.badge"), p, h: 22)
                : CraftBorderedButton(title: loc.ui("brain.primary.set"), height: 26, horizontalPadding: 9, palette: p) { vm.setBrainPrimary(ep.id) }
            rows.append(_bSurf(_bh(10, [
                brainBrandBadge(ep.brandIconId, fallbackSymbol: "globe", palette: p),
                _bv(2, [
                    flxText(ep.displayName, 13, .medium, p.textPrimary).flxLineLimit(1),
                    _bh(5, [CraftStatusDot(color: p.statusGreen, size: 5.5), flxText(maskBadge, 11, .regular, p.textSecondary, .monospaced).flxLineLimit(1)])
                ]),
                flxSpacer(6), priAction
            ]).flxPad(flxEdge(12, 10)), p))
        }
        if !cfg.externalAssistants.isEmpty {
            rows.append(externalAssistantsTab(vm: vm, loc: loc, p: p))
        }
        return _bv(8, rows)
    }

    @inline(never)
    private static func addModelActionRow(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let open = vm.brainState.addModelExpanded
        return _bh(8, [
            CraftBorderedButton(
                title: loc.ui(open ? "brain.add_model_close" : "brain.add_model_btn"),
                height: 28,
                horizontalPadding: 11,
                palette: p
            ) {
                vm.brainState.addModelExpanded.toggle(); vm.brainState.notifyChange()
            },
            CraftBorderedButton(title: loc.ui("brain.empty.borrow_lease"), height: 28, horizontalPadding: 11, palette: p) {
                vm.openBrainShareModal()
            },
            flxSpacer()
        ])
    }

    @inline(never)
    private static func addModelDrawer(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        return _bv(10, [
            flxDivider(p.hairline),
            flxSegmented(
                labels: [loc.ui("brain.tabs.local"), loc.ui("brain.tabs.cloud"), loc.ui("brain.tabs.external")],
                selected: st.activeTab, palette: p, equalWidth: true
            ) { vm.brainState.activeTab = $0; vm.brainState.notifyChange() },
            st.activeTab == 0 ? localToolsTab(vm: vm, loc: loc, p: p)
                : (st.activeTab == 1 ? cloudModelsTab(vm: vm, loc: loc, p: p) : externalAssistantsTab(vm: vm, loc: loc, p: p))
        ])
    }

    /// Bottom card: `External Capabilities (MCP / CLI)` — ready badge + plain-language description +
    /// 1-click `Copy MCP Config` & `Copy CLI Commands` + on-demand `View` JSON toggle.
    @inline(never)
    private static func externalCapabilitiesCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        var rows: [AnyView] = [
            _bh(8, [
                brainBrandBadge("mcp", fallbackSymbol: "terminal", boxSize: 28, iconSize: 16, palette: p),
                flxText(loc.ui("brain.expose.title"), 13.5, .semibold, p.textPrimary).flxLineLimit(1),
                flxSpacer(6),
                _bh(5, [
                    CraftStatusDot(color: p.statusGreen, size: 5.5),
                    flxText(loc.ui("brain.expose.ready"), 11, .medium, p.textSecondary)
                ]).flxPad(.horizontal, 8).flxFrame(height: 22).craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
            ]),
            flxText(loc.ui("brain.expose.desc"), 12, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
            _bh(8, [
                CraftPrimaryButton(
                    title: loc.ui(st.mcpCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_mcp"),
                    systemImage: st.mcpCopiedNotice ? "checkmark" : "doc.on.doc",
                    height: 28, horizontalPadding: 11, fontSize: 11.5, palette: p
                ) { copyExposeText(SovereignBrainConfig.mcpServerConfigJson, isMcp: true, vm: vm) },
                CraftBorderedButton(
                    title: loc.ui(st.cliCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_cli"),
                    systemImage: st.cliCopiedNotice ? "checkmark" : "terminal",
                    height: 28, horizontalPadding: 11, palette: p
                ) { copyExposeText(SovereignBrainConfig.cliQuickCommands, isMcp: false, vm: vm) },
                flxSpacer(6),
                _flxPlainBtn(
                    flxText(loc.ui(st.exposeJsonExpanded ? "brain.expose.hide_json" : "brain.expose.view_json"), 11.5, .medium, p.textSecondary)
                        .flxPad(.horizontal, 6).flxFrame(height: 24)
                ) {
                    st.exposeJsonExpanded.toggle(); st.notifyChange()
                }
            ])
        ]
        if st.exposeJsonExpanded {
            rows.append(
                flxText(SovereignBrainConfig.mcpServerConfigJson, 11, .regular, p.textSecondary, .monospaced)
                    .flxFixed(horizontal: false, vertical: true)
                    .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                    .ltrTechnicalField().flxPad(10)
                    .craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 8, lineWidth: 0.5)
            )
        }
        return _bv(10, rows).flxPad(14).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    private static func copyExposeText(_ text: String, isMcp: Bool, vm: AppViewModel) {
        let st = vm.brainState
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        if isMcp { st.mcpCopiedNotice = true } else { st.cliCopiedNotice = true }
        st.notifyChange()
        flxTask {
            try? await Task.sleep(nanoseconds: 1_800_000_000)
            if isMcp { st.mcpCopiedNotice = false } else { st.cliCopiedNotice = false }
            st.notifyChange()
        }
    }

    @inline(never)
    private static func localToolsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let ready = vm.brainState.config.readyLocalTools
        var readyBrands: Set<String> = []
        var localModels: [BrainModelEntry] = []
        for ep in ready {
            readyBrands.insert(ep.brandIconId ?? ep.provider.lowercased())
            if ep.isLocalOfflineCapable { localModels.append(contentsOf: ep.models) }
        }
        var uninstalled: [(String, String)] = []
        for t in knownLocalTools where !readyBrands.contains(t.1) { uninstalled.append(t) }

        var blocks: [AnyView] = []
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
        var uRows: [AnyView] = [
            _bh(8, [
                flxText(loc.ui("brain.local.uninstalled_header", params: ["count": "\(uninstalled.count)"]), 11.5, .medium, p.textSecondary),
                flxSpacer(),
                _flxPlainBtn(flxIcon("arrow.clockwise", 11, .regular, p.textSecondary)) { vm.reloadBrainConfig() }
            ]).flxPad(flxEdge(10, 8)),
            flxDivider(p.hairline).flxPad(.horizontal, 10)
        ]
        for t in uninstalled {
            uRows.append(_bh(10, [brainBrandBadge(t.1, fallbackSymbol: "terminal", boxSize: 24, iconSize: 15, palette: p).flxOpacity(0.55), flxText(t.0, 12, .medium, p.textSecondary), flxSpacer()]).flxPad(flxEdge(10, 5)))
        }
        blocks.append(_bSurf(_bv(2, uRows).flxPad(.bottom, 6), p, 9))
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
