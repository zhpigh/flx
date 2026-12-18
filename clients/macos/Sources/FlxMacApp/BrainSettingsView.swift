// SPDX-License-Identifier: Apache-2.0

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
    (secure ? AnyView(SecureField(placeholder, text: text)) : AnyView(TextField(placeholder, text: text)))
        .flxPlainTextField().flxSetFont(flxFont(11.5, .regular, mono ? .monospaced : .default))
        .flxPad(.horizontal, 9).flxFrame(height: height)
        .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
}

@inline(never) func _bv(_ s: CGFloat, _ items: [AnyView]) -> AnyView { flxVList(alignment: .leading, spacing: s, items) }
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
        flxText(title, 12, .medium, p.textPrimary), flxSpacer(),
        flxIcon(open ? "chevron.up" : "chevron.down", 10, .medium, p.textSecondary)
    ]).flxPad(flxEdge(padH, padV)).flxShapeRect(), action: onTap)
}
@inline(never) func _bPill(_ text: String, _ p: FlxCraftPalette, h: CGFloat = 18) -> AnyView {
    flxText(text, h > 20 ? 11 : 10, .medium, p.textSecondary)
        .flxPad(.horizontal, h > 20 ? 9 : 6).flxFrame(height: h)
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
    let m = Menu {
        ForEach(0..<items.count, id: \.self) { i in
            let it = items[i]
            Button(it.title, role: it.destructive ? .destructive : nil, action: it.action)
        }
    } label: { label }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
    let sized = fullWidth ? AnyView(m) : AnyView(m.fixedSize())
    if let a = accessibilityLabel { return AnyView(sized.accessibilityLabel(Text(a))) }
    return sized
}

@MainActor @inline(never)
func brainDropdownMenu(title: String, items: [BrainMenuEntry], height: CGFloat = 26, fullWidth: Bool = false, palette p: FlxCraftPalette) -> AnyView {
    var row: [AnyView] = [flxText(title, 11.5, .regular, p.textPrimary).flxLineLimit(1)]
    if fullWidth { row.append(flxSpacer(4)) }
    row.append(flxIcon("chevron.up.chevron.down", 9, .medium, p.textSecondary))
    let box = _bh(6, row).flxPad(.horizontal, 9).flxFrame(height: height)
        .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)
    return brainMenu(items: items, label: box, fullWidth: fullWidth)
}

@MainActor @inline(never)
func brainEndpointMoreMenu(_ ep: BrainEndpointEntry, isPrimary: Bool, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
    let canBePrimary = ep.effectiveKind != .externalAgent && ep.enabled
    var entries: [BrainMenuEntry] = [
        BrainMenuEntry(loc.ui("brain.action.edit")) { vm.beginEditingBrainEndpoint(ep.id) }
    ]
    if canBePrimary && !isPrimary {
        entries.append(BrainMenuEntry(loc.ui("brain.primary.set")) { vm.setBrainPrimary(ep.id) })
    }
    entries.append(BrainMenuEntry(loc.ui(ep.enabled ? "brain.action.disable" : "brain.action.enable")) {
        vm.setBrainEndpointEnabled(ep.id, enabled: !ep.enabled)
    })
    entries.append(BrainMenuEntry(loc.ui("brain.share.action")) { vm.openBrainShareModal(endpointId: ep.id) })
    entries.append(BrainMenuEntry(loc.ui("brain.action.delete"), destructive: true) {
        vm.brainState.pendingDeleteEndpointId = ep.id
        vm.brainState.notifyChange()
    })
    let lbl = flxIcon("ellipsis", 12, .medium, p.textSecondary)
        .flxFrame(width: 26, height: 26)
        .craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 7, lineWidth: 0.5)
    return brainMenu(items: entries, label: lbl, accessibilityLabel: loc.ui("brain.action.more"))
}

@MainActor @inline(never)
func brainPendingDeleteBar(_ ep: BrainEndpointEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
    _bh(8, [
        flxText(loc.ui("brain.action.confirm_delete") + " · \(FlxBrainSettingsUI.cleanBrandName(ep.displayName, provider: ep.provider))", 11.5, .medium, p.statusRed).flxLineLimit(1),
        flxSpacer(4),
        CraftBorderedButton(title: loc.ui("add.cancel"), height: 24, horizontalPadding: 9, palette: p) {
            vm.brainState.pendingDeleteEndpointId = nil; vm.brainState.notifyChange()
        },
        CraftBorderedButton(title: loc.ui("brain.action.delete"), destructive: true, height: 24, horizontalPadding: 9, palette: p) {
            vm.deleteBrainEndpoint(ep.id)
        }
    ]).flxPad(flxEdge(12, 8)).craftBoxSurface(fill: p.statusRed.opacity(0.08), border: p.statusRed.opacity(0.28), radius: 8, lineWidth: 0.5)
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
            ("deepseek", "DeepSeek", "deepseek"), ("doubao", loc.ui("brain.provider.doubao"), "doubao"),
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
        var name = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        for suffix in [" CLI", " cli", " Harness", " harness"] {
            if name.hasSuffix(suffix) {
                name = String(name.dropLast(suffix.count)).trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        let lower = name.lowercased()
        if lower == "claude code" || lower == "claudecode" || lower == "claude-code" { return "Claude" }
        if lower == "geminicli" || lower == "gemini-cli" { return "Gemini" }
        if lower.isEmpty {
            let p = provider.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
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
                    flxText(loc.ui("brain.empty.title"), 14, .semibold, p.textPrimary),
                    flxText(loc.ui("brain.empty.subtitle"), 12, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
                ]),
                _bh(8, [
                    CraftPrimaryButton(title: loc.ui("brain.add_model_btn"), height: 28, horizontalPadding: 12, fontSize: 12, palette: p) {
                        vm.openAddBrainModal(category: 0)
                    },
                    CraftBorderedButton(title: loc.ui("brain.scan_local_tools"), height: 28, horizontalPadding: 11, palette: p) {
                        flxTask { await vm.scanLocalBrainTools() }
                    },
                    CraftBorderedButton(title: loc.ui("brain.empty.borrow_lease"), height: 28, horizontalPadding: 11, palette: p) {
                        vm.openBrainShareModal()
                    }
                ])
            ]).flxFlexFrame(maxWidth: .infinity, alignment: .leading).flxPad(14).craftElevatedCard(palette: p, cornerRadius: 12)
        }
        let brandTitle = cleanBrandName(pri.displayName, provider: pri.provider)
        let modelTitle = pri.selectedModel?.displayName ?? pri.selectedModelId
        let fullName = (modelTitle.map { !$0.isEmpty } ?? false) ? "\(brandTitle) · \(modelTitle ?? "")" : brandTitle
        let selMod = pri.selectedModel
        let speedStr = BrainSpeedFormatter.formatSpeed(ttftMs: selMod?.ttftMs, tokPerSec: selMod?.tokPerSec, localeStore: loc)
        let statusKey = BrainSpeedFormatter.statusCopyKey(for: selMod?.benchStatus)
        let statusText = statusKey.map { loc.ui($0) } ?? loc.ui("brain.local.logged_in")
        let dotCol = statusKey != nil ? brainBenchDotColor(selMod?.benchStatus, palette: p) : p.statusGreen
        let isProbing = vm.brainState.probingEndpointIds.contains(pri.id)
        let fallbackSym = pri.effectiveKind == .localTool ? "terminal" : "globe"

        return _bh(10, [
            brainBrandBadge(pri.brandIconId, fallbackSymbol: fallbackSym, boxSize: 32, iconSize: 20, palette: p),
            _bv(3, [
                _bh(6, [
                    _bPill(loc.ui("brain.primary.badge"), p, h: 18),
                    flxText(fullName, 13.5, .semibold, p.textPrimary).flxLineLimit(1)
                ]),
                _bh(5, [
                    CraftStatusDot(color: dotCol, size: 6),
                    flxText(statusText, 11.5, .regular, p.textSecondary).flxLineLimit(1),
                    flxText("·", 11.5, .regular, p.textTertiary),
                    flxNumericText(speedStr, 11.5, .regular, p.textSecondary).flxLineLimit(1)
                ])
            ]),
            flxSpacer(4),
            CraftBorderedButton(
                title: loc.ui(isProbing ? "brain.action.probing" : "brain.action.probe"),
                height: 28, horizontalPadding: 10, palette: p, disabled: isProbing
            ) { flxTask { await vm.probeBrainEndpointSpeed(endpointId: pri.id) } },
            CraftBorderedButton(title: loc.ui("brain.share.action"), height: 28, horizontalPadding: 10, palette: p) {
                vm.openBrainShareModal(endpointId: pri.id)
            },
            CraftBorderedButton(title: loc.ui("brain.add_model_btn"), height: 28, horizontalPadding: 10, palette: p) {
                vm.openAddBrainModal(category: 0)
            }
        ]).flxPad(flxEdge(14, 12)).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    // MARK: - Block 2: Unified Thinking Depth Row (Auto / Off / Low / Medium / High)

    @inline(never)
    private static func reasoningEffortBar(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let all = BrainReasoningEffort.all
        let labels = all.map { loc.ui("brain.thinking.\($0.rawValue)") }
        let idx = all.firstIndex(of: vm.brainState.config.reasoningEffort) ?? 0
        return _bh(10, [
            flxText(loc.ui("brain.thinking.label"), 12.5, .medium, p.textPrimary),
            flxSpacer(8),
            flxSegmented(labels: labels, selected: idx, palette: p, compact: true) {
                vm.setBrainReasoningEffort(all[$0])
            }
        ]).flxPad(flxEdge(14, 9)).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    // MARK: - Block 3: Main-Screen 3-Tab Switcher (Local / Cloud / External)

    @inline(never)
    private static func mainThreeTabsSection(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        let tabIdx = min(2, max(0, st.activeTab))
        let rightAction: AnyView
        if tabIdx == 0 {
            rightAction = CraftBorderedButton(
                title: loc.ui("brain.scan_local_tools"),
                systemImage: "arrow.clockwise",
                height: 28, horizontalPadding: 10, palette: p, disabled: st.isScanningLocal
            ) { flxTask { await vm.scanLocalBrainTools() } }
        } else if tabIdx == 1 {
            rightAction = CraftBorderedButton(title: loc.ui("brain.add_model_btn"), height: 28, horizontalPadding: 10, palette: p) {
                vm.openAddBrainModal(category: 0)
            }
        } else {
            rightAction = CraftBorderedButton(title: "+ \(loc.ui("brain.external.add_title"))", height: 28, horizontalPadding: 10, palette: p) {
                vm.openAddBrainModal(category: 1)
            }
        }
        let tabHeader = _bh(8, [
            flxSegmented(
                labels: [loc.ui("brain.tabs.local"), loc.ui("brain.tabs.cloud"), loc.ui("brain.tabs.external")],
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
                flxText(loc.ui("brain.expose.title"), 13, .semibold, p.textPrimary).flxLineLimit(1),
                flxSpacer(6),
                _bh(6, [
                    CraftStatusDot(color: p.statusGreen, size: 6),
                    flxText(loc.ui("brain.expose.ready"), 11.5, .medium, p.textSecondary)
                ])
            ]),
            flxText(loc.ui("brain.expose.desc"), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
            _bh(8, [
                CraftBorderedButton(
                    title: loc.ui(st.mcpCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_mcp"),
                    systemImage: st.mcpCopiedNotice ? "checkmark" : "doc.on.doc",
                    height: 26, horizontalPadding: 10, palette: p
                ) { copyExposeText(SovereignBrainConfig.mcpServerConfigJson, isMcp: true, vm: vm) },
                CraftBorderedButton(
                    title: loc.ui(st.cliCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_cli"),
                    systemImage: st.cliCopiedNotice ? "checkmark" : "terminal",
                    height: 26, horizontalPadding: 10, palette: p
                ) { copyExposeText(SovereignBrainConfig.cliQuickCommands, isMcp: false, vm: vm) },
                flxSpacer(6),
                _flxPlainBtn(
                    flxText(loc.ui(st.exposeJsonExpanded ? "brain.expose.hide_json" : "brain.expose.view_json"), 11.5, .medium, p.textSecondary)
                        .flxPad(.horizontal, 6).flxFrame(height: 24)
                ) { st.exposeJsonExpanded.toggle(); st.notifyChange() }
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
        return _bv(8, rows).flxPad(12).craftElevatedCard(palette: p, cornerRadius: 12)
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
