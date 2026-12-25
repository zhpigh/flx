// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import AppKit
import FlxClientCore
import SwiftUI

/// Official brand squircle badge (`sovereign-brain-ui.md` §4.2): verbatim `@lobehub/icons-static-svg`
/// mono vector tinted to `#141414` (light) / `#EFEFEF` (dark) on a subtle borderless/hairline squircle.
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
        radius: 8, lineWidth: 0.5
    )
}

@MainActor @inline(never)
func brainInputField(_ placeholder: String, text: Binding<String>, secure: Bool = false, mono: Bool = false, height: CGFloat = 28, palette: FlxCraftPalette) -> AnyView {
    let field: AnyView = secure
        ? AnyView(SecureField(placeholder, text: text)).flxPlainTextField().flxSetFont(flxFont(11.5, .regular, mono ? .monospaced : .default))
        : flxTextField(placeholder, text: text, size: 11.5, design: mono ? .monospaced : .default, color: palette.textPrimary)
    return field.flxPadH(9).flxFrame(height: height)
        .flxBox(palette, 9, 6, 7)
}

@inline(never) func _bv(_ s: CGFloat, _ items: [AnyView]) -> AnyView { flxVL(s, items) }
@inline(never) func _bh(_ s: CGFloat, _ items: [AnyView]) -> AnyView { flxHList(spacing: s, items) }
@inline(never) func _bSurf(_ v: AnyView, _ p: FlxCraftPalette, _ r: CGFloat = 8) -> AnyView {
    v.craftBg(p.cardSecondary, radius: r)
}
@inline(never) func brainBox(_ content: AnyView, _ p: FlxCraftPalette, pad: CGFloat = 12, radius: CGFloat = 8) -> AnyView {
    _bSurf(content.flxPad(pad), p, radius)
}
@MainActor @inline(never) func brainBind(_ vm: AppViewModel, _ kp: ReferenceWritableKeyPath<Wave48BrainState, String>) -> Binding<String> {
    Binding(get: { vm.brainState[keyPath: kp] }, set: { vm.brainState[keyPath: kp] = $0; vm.brainState.notifyChange() })
}
@MainActor @inline(never) func brainDisclosureHeader(_ title: String, open: Bool, padH: CGFloat, padV: CGFloat, _ p: FlxCraftPalette, onTap: @escaping () -> Void) -> AnyView {
    _flxPlainBtn(_bh(6, [
        p.t(title, _fs(24, 1, 21)), flxSpacer(),
        p.ic(open ? "chevron.up" : "chevron.down", _fs(20, 1, 22))
    ]).flxPad(padH, padV).flxShapeRect(), action: onTap)
}
@inline(never) func _bPill(_ text: String, _ p: FlxCraftPalette, h: CGFloat = 18) -> AnyView {
    flxText(text, h > 20 ? 11 : 10, .medium, p.textSecondary)
        .flxPadH(h > 20 ? 9 : 6).flxFrame(height: h)
        .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
}

@inline(never) func brainBenchDotColor(_ status: String?, palette p: FlxCraftPalette) -> Color {
    switch (status ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "available", "ok": return p.statusGreen
    case "rate_limited_429", "429", "deprecated_404", "404": return p.statusAmber
    case "unauthorized", "401", "403", "timeout", "unreachable", "error": return p.statusRed
    default: return p.textTertiary
    }
}

struct BrainMenuEntry {
    let title: String
    let destructive: Bool
    let action: () -> Void
    init(_ title: String, destructive: Bool = false, action: @escaping () -> Void) {
        self.title = title; self.destructive = destructive; self.action = action
    }
}

@MainActor @inline(never)
func brainMenu(items: [BrainMenuEntry], label: AnyView, accessibilityLabel: String? = nil, fullWidth: Bool = false) -> AnyView {
    flxMenu(
        items.map { .item($0.title, destructive: $0.destructive, action: $0.action) },
        label: label, hiddenIndicator: true, fixed: !fullWidth, accessibilityLabel: accessibilityLabel
    )
}

@MainActor @inline(never)
func brainDropdownMenu(title: String, items: [BrainMenuEntry], height: CGFloat = 26, fullWidth: Bool = false, palette p: FlxCraftPalette) -> AnyView {
    var row: [AnyView] = [p.t(title, _fs(23, 0, 21, 1))]
    if fullWidth { row.append(flxSpacer(4)) }
    row.append(p.ic("chevron.up.chevron.down", _fs(18, 1, 22)))
    let box = _bh(6, row).flxPadH(9).flxFrame(height: height)
        .flxBox(p, 9, 6, 7)
    return brainMenu(items: items, label: box, fullWidth: fullWidth)
}

@MainActor @inline(never)
func brainEndpointMoreMenu(_ ep: BrainEndpointEntry, isPrimary: Bool, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
    let canBePrimary = ep.effectiveKind != .externalAgent && ep.enabled
    var entries: [BrainMenuEntry] = [
        BrainMenuEntry(loc.ui(_Uk.brain_action_edit)) { vm.beginEditingBrainEndpoint(ep.id) }
    ]
    if canBePrimary && !isPrimary {
        entries.append(BrainMenuEntry(loc.ui(_Uk.brain_primary_set)) { vm.setBrainPrimary(ep.id) })
    }
    entries.append(BrainMenuEntry(loc.ui(ep.enabled ? "brain.action.disable" : "brain.action.enable")) {
        vm.setBrainEndpointEnabled(ep.id, enabled: !ep.enabled)
    })
    entries.append(BrainMenuEntry(loc.ui(_Uk.brain_share_action)) { vm.openBrainShareModal(endpointId: ep.id) })
    entries.append(BrainMenuEntry(loc.ui(_Uk.brain_action_delete), destructive: true) {
        vm.brainState.pendingDeleteEndpointId = ep.id
        vm.brainState.notifyChange()
    })
    let lbl = p.ic("ellipsis", _fs(24, 1, 22))
        .flxFrame(width: 26, height: 26)
        .flxBox(p, 4, 6, 7)
    return brainMenu(items: entries, label: lbl, accessibilityLabel: loc.ui(_Uk.brain_action_more))
}

@MainActor @inline(never)
func brainPendingDeleteBar(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
    _bh(8, [
        p.t(loc.ui(_Uk.brain_action_confirm_delete) + " · \(FlxBrainSettingsUI.cleanBrandName(ep.displayName, provider: ep.provider))", _fs(23, 1, 30, 1)),
        flxSpacer(4),
        p.ub(loc, _Uk.add_cancel, nil, _bf(24, 9, 24, false, false)) {
            vm.brainState.pendingDeleteEndpointId = nil; vm.brainState.notifyChange()
        },
        p.ub(loc, _Uk.brain_action_delete, nil, _bf(24, 9, 24, true, false)) {
            vm.deleteBrainEndpoint(ep.id)
        }
    ]).flxPad(12, 8).craftBoxSurface(fill: p.statusRed.opacity(0.08), border: p.statusRed.opacity(0.28), radius: 8, lineWidth: 0.5)
}

/// Complete 5-block `Settings -> AI & Models` (`sovereign.brain.v1` · lux SSOT):
/// 1. Compact Primary Summary Card (~60pt single-row with Probe / Sync-Share / + Add Model always visible above the fold)
/// 2. Unified Thinking Depth 5-segment neutral control (Auto / Off / Low / Medium / High; auto-hidden when unsupported)
/// 3. Main-Screen 3-Tab Switcher (Local Tools / Cloud Models / External Assistants) with live rows & strict Orca isolation
/// 4. Default-collapsed 5-Slot Scene Preferences (privacy_local restricted to local models only)
/// 5. Compact bottom External Capabilities (MCP / CLI) card (single 6pt green dot + 1-click Copy + expandable View)
@MainActor
enum FlxBrainSettingsUI {
    static func cloudPresets(loc: GlobalLocaleStore) -> [(String, String, String)] {
        [
            ("gemini", "Gemini", "gemini"), ("openai", "OpenAI", "openai"), ("qwen", "Qwen", "qwen"),
            ("deepseek", "DeepSeek", "deepseek"), ("doubao", loc.ui(_Uk.brain_provider_doubao), "doubao"),
            ("anthropic", "Anthropic", "anthropic")
        ]
    }

    static let knownLocalTools: [(String, String)] = [
        ("Antigravity", "antigravity"), ("Claude", "claudecode"), ("Codex", "codex"),
        ("Gemini", "geminicli"), ("OpenCode", "opencode"), ("Cursor", "cursor"),
        ("Ollama", "ollama"), ("LM Studio", "lmstudio"), ("Apple MLX", "apple")
    ]

    static let scenarioRows: [(String, String, String, Bool)] = [
        ("daily_thinking", "brain.scene.planning", "brain.scene.planning.desc", false),
        ("realtime_live", "brain.scene.realtime", "brain.scene.realtime.desc", false),
        ("fast_translate", "brain.scene.fast", "brain.scene.fast.desc", false),
        ("vision_gui", "brain.scene.vision", "brain.scene.vision.desc", false),
        ("privacy_local", "brain.scene.offline", "brain.scene.offline.desc", true)
    ]

    /// Strip `CLI` / `Harness` engineering suffixes to show pure brand names (`Claude`, `Codex`, `Gemini`, `Ollama`).
    static func cleanBrandName(_ raw: String, provider: String = "") -> String {
        var name = _flxTrim(raw)
        for suffix in [" CLI", " cli", " Harness", " harness"] {
            if name.hasSuffix(suffix) {
                name = String(name.dropLast(suffix.count)).trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        let lower = _flxLow(name)
        if lower == "claude code" || lower == "claudecode" || lower == "claude-code" { return "Claude" }
        if lower == "geminicli" || lower == "gemini-cli" { return "Gemini" }
        if lower.isEmpty {
            let p = _flxTrimLow(provider)
            if p == "claudecode" { return "Claude" }
            if p == "geminicli" { return "Gemini" }
            return provider.isEmpty ? "AI" : provider
        }
        return name
    }

    @inline(never)
    static func settingsSection(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        var blocks: [AnyView] = [primarySummaryCard(vm: viewModel, loc: localeStore, p: palette)]
        if let pri = viewModel.brainState.config.primaryEndpoint, pri.supportsReasoning {
            blocks.append(reasoningEffortBar(vm: viewModel, loc: localeStore, p: palette))
        }
        blocks.append(mainThreeTabsSection(vm: viewModel, loc: localeStore, p: palette))
        blocks.append(scenePreferencesBlock(vm: viewModel, loc: localeStore, p: palette))
        blocks.append(externalCapabilitiesCard(vm: viewModel, loc: localeStore, p: palette))
        return _bv(12, blocks).flxPad(.bottom, 12)
    }

    // MARK: - Block 1: Compact Primary Summary Card (~60pt) or Calm 0-Key Empty Card

    @inline(never)
    private static func primarySummaryCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        guard let pri = cfg.primaryEndpoint else {
            return _bv(10, [
                _bv(4, [
                    p.u(loc, _Uk.brain_empty_title, _fs(28, 2, 21)),
                    p.u(loc, _Uk.brain_empty_subtitle, _fs(24, 0, 22, 2))
                ]),
                _bh(8, [
                    CraftPrimaryButton(title: loc.ui(_Uk.brain_add_model_btn), height: 28, horizontalPadding: 12, fontSize: 12, palette: p) {
                        vm.openAddBrainModal(category: 0)
                    },
                    p.ubt(loc, _Uk.brain_scan_local_tools, nil, _bf(28, 11, 24, false, false)) { await vm.scanLocalBrainTools() },
                    p.ub(loc, _Uk.brain_empty_borrow_lease, nil, _bf(28, 11, 24, false, false)) {
                        vm.openBrainShareModal()
                    }
                ])
            ]).flxFillWLead().flxCard(p, 14, 14)
        }
        let brandTitle = cleanBrandName(pri.displayName, provider: pri.provider)
        let modelTitle = pri.selectedModel?.displayName ?? pri.selectedModelId
        let fullName = (modelTitle.map { !$0.isEmpty } ?? false) ? "\(brandTitle) · \(modelTitle ?? "")" : brandTitle
        let selMod = pri.selectedModel
        let speedStr = BrainSpeedFormatter.formatSpeed(ttftMs: selMod?.ttftMs, tokPerSec: selMod?.tokPerSec, localeStore: loc)
        let statusKey = BrainSpeedFormatter.statusCopyKey(for: selMod?.benchStatus)
        let statusText = statusKey.map { loc.ui($0) } ?? loc.ui(_Uk.brain_local_logged_in)
        let dotCol = statusKey != nil ? brainBenchDotColor(selMod?.benchStatus, palette: p) : p.statusGreen
        let isProbing = vm.brainState.probingEndpointIds.contains(pri.id)
        let fallbackSym = pri.effectiveKind == .localTool ? "terminal" : "globe"

        return _bh(10, [
            brainBrandBadge(pri.brandIconId, fallbackSymbol: fallbackSym, boxSize: 32, iconSize: 20, palette: p),
            _bv(3, [
                _bh(6, [
                    _bPill(loc.ui(_Uk.brain_primary_badge), p, h: 18),
                    p.t(fullName, _fs(27, 2, 21, 1))
                ]),
                _bh(5, [
                    CraftStatusDot(color: dotCol),
                    p.t(statusText, _fs(23, 0, 22, 1)),
                    p.t("·", _fs(23, 0, 23)),
                    p.n(speedStr, _fs(23, 0, 22, 1))
                ])
            ]),
            flxSpacer(4),
            p.bt(loc.ui(isProbing ? "brain.action.probing" : "brain.action.probe"), nil, _bf(28, 10, 24, false, isProbing)) { await vm.probeBrainEndpointSpeed(endpointId: pri.id) },
            p.ub(loc, _Uk.brain_share_action, nil, _bf(28, 10, 24, false, false)) {
                vm.openBrainShareModal(endpointId: pri.id)
            },
            p.ub(loc, _Uk.brain_add_model_btn, nil, _bf(28, 10, 24, false, false)) {
                vm.openAddBrainModal(category: 0)
            }
        ]).flxCard(p, 14, 12)
    }

    // MARK: - Block 2: Unified Thinking Depth Row (Auto / Off / Low / Medium / High)

    @inline(never)
    private static func reasoningEffortBar(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let all = BrainReasoningEffort.all
        let labels = all.map { loc.ui("brain.thinking.\($0.rawValue)") }
        let idx = all.firstIndex(of: vm.brainState.config.reasoningEffort) ?? 0
        return _bh(10, [
            p.u(loc, _Uk.brain_thinking_label, _fs(25, 1, 21)),
            flxSpacer(8),
            flxSegmented(labels: labels, selected: idx, palette: p, compact: true) {
                vm.setBrainReasoningEffort(all[$0])
            }
        ]).flxCard(p, 14, 9)
    }

    // MARK: - Block 3: Main-Screen 3-Tab Switcher (Local / Cloud / External)

    @inline(never)
    private static func mainThreeTabsSection(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let tabIdx = min(2, max(0, st.activeTab))
        let rightAction: AnyView
        if tabIdx == 0 {
            rightAction = p.ubt(loc, _Uk.brain_scan_local_tools, "arrow.clockwise", _bf(28, 10, 24, false, st.isScanningLocal)) { await vm.scanLocalBrainTools() }
        } else if tabIdx == 1 {
            rightAction = p.ub(loc, _Uk.brain_add_model_btn, nil, _bf(28, 10, 24, false, false)) {
                vm.openAddBrainModal(category: 0)
            }
        } else {
            rightAction = p.b("+ \(loc.ui(_Uk.brain_external_add_title))", nil, _bf(28, 10, 24, false, false)) {
                vm.openAddBrainModal(category: 1)
            }
        }
        let tabHeader = _bh(8, [
            flxSegmented(
                labels: [loc.ui(_Uk.brain_tabs_local), loc.ui(_Uk.brain_tabs_cloud), loc.ui(_Uk.brain_tabs_external)],
                selected: tabIdx, palette: p
            ) {
                vm.brainState.activeTab = $0
                vm.brainState.cloudNotice = nil
                vm.brainState.notifyChange()
            },
            flxSpacer(6),
            rightAction
        ])
        let tabBody: AnyView = tabIdx == 0
            ? localToolsTab(vm: vm, loc: loc, p: p)
            : (tabIdx == 1 ? cloudModelsTab(vm: vm, loc: loc, p: p) : externalAssistantsTab(vm: vm, loc: loc, p: p))
        return _bv(10, [tabHeader, tabBody])
    }

    // MARK: - Block 5: Compact Bottom External Capabilities (MCP / CLI) Single Card

    @inline(never)
    private static func externalCapabilitiesCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        var rows: [AnyView] = [
            _bh(8, [
                brainBrandBadge("mcp", fallbackSymbol: "terminal", boxSize: 26, iconSize: 15, palette: p),
                p.u(loc, _Uk.brain_expose_title, _fs(26, 2, 21, 1)),
                flxSpacer(6),
                _bh(6, [
                    CraftStatusDot(color: p.statusGreen, size: 6),
                    p.u(loc, _Uk.brain_expose_ready, _fs(23, 1, 22))
                ])
            ]),
            p.u(loc, _Uk.brain_expose_desc, _fs(23, 0, 22, 2)),
            _bh(8, [
                p.b(loc.ui(st.mcpCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_mcp"), st.mcpCopiedNotice ? "checkmark" : "doc.on.doc", _bf(26, 10, 24, false, false)) { copyExposeText(SovereignBrainConfig.mcpServerConfigJson, isMcp: true, vm: vm) },
                p.b(loc.ui(st.cliCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_cli"), st.cliCopiedNotice ? "checkmark" : "terminal", _bf(26, 10, 24, false, false)) { copyExposeText(SovereignBrainConfig.cliQuickCommands, isMcp: false, vm: vm) },
                flxSpacer(6),
                _flxPlainBtn(
                    p.u(loc, st.exposeJsonExpanded ? "brain.expose.hide_json" : "brain.expose.view_json", _fs(23, 1, 22))
                        .flxPadH(6).flxFrame(height: 24)
                ) { st.exposeJsonExpanded.toggle(); st.notifyChange() }
            ])
        ]
        if st.exposeJsonExpanded {
            rows.append(
                p.m(SovereignBrainConfig.mcpServerConfigJson, _fs(22, 0, 22))
                    .flxWrap()
                    .flxFillWLead()
                    .ltrTechnicalField().flxPad(10)
                    .flxBox(p, 4, 6, 8)
            )
        }
        return _bv(8, rows).flxCard(p, 12, 12)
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
}
#endif
