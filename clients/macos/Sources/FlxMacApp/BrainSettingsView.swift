// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Official brand squircle badge (`sovereign-brain-ui.md` §2.1 / §4.2): verbatim `@lobehub/icons-static-svg`
/// mono vector tinted to `#141414` (light) / `#EFEFEF` (dark) on a borderless subtle squircle.
@inline(never)
func brainBrandBadge(_ brandId: String?, fallbackSymbol: String = "globe", boxSize: CGFloat = 28, iconSize: CGFloat = 18, palette: FlxCraftPalette) -> AnyView {
    let glyph: AnyView
    if let bid = brandId, let nsImg = SovereignBrandIcons.makeImage(brandId: bid, size: iconSize, isDark: palette.isDark) {
        glyph = Image(nsImage: nsImg).interpolation(.high).resizable().flxFrame(width: iconSize, height: iconSize)
    } else {
        glyph = flxIcon(fallbackSymbol, iconSize * 0.72, .regular, palette.textSecondary)
    }
    return glyph.flxFrame(width: boxSize, height: boxSize).craftBg(
        palette.isDark ? Color(hex: 0x212121) : Color(hex: 0xF4F4F4),
        radius: 8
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
@inline(never) func _bPill(_ text: String, _ p: FlxCraftPalette, h: CGFloat = 18) -> AnyView {
    flxText(text, h > 20 ? 11 : 10, .medium, p.textSecondary)
        .flxPad(.horizontal, h > 20 ? 10 : 6).flxFrame(height: h)
        .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
}

/// Strictly aligned 3-block `Settings -> AI & Models` (`sovereign-brain-ui.md` §2):
/// 1. Single grouped list card of ready engines (pure brand names, borderless official SVGs, flush Primary/Set Primary)
/// 2. Single-row light action bar (`+ Add Model` + `Scan Local Tools` on left, `Sync / Share` flush right)
/// 3. Bottom `External Capabilities (MCP / CLI)` card (`6pt` green dot + Ready, 1-line copy, Copy MCP/CLI + View JSON)
/// All 3 categories (`Local Tools / Cloud Models / External Assistants`) live exclusively inside the `+ Add Model` modal.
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
        _bv(16, [
            readyEnginesCard(vm: viewModel, loc: localeStore, p: palette),
            singleActionBar(vm: viewModel, loc: localeStore, p: palette),
            externalCapabilitiesCard(vm: viewModel, loc: localeStore, p: palette)
        ])
    }

    // MARK: - Block 1: Ready Engines Grouped List Card (or Calm Empty Card)

    @inline(never)
    private static func readyEnginesCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let readyEndpoints = cfg.readyLocalTools + cfg.cloudEndpoints + cfg.externalAssistants
        if readyEndpoints.isEmpty {
            return _bv(6, [
                flxText(loc.ui("brain.empty.calm_title"), 14, .semibold, p.textPrimary),
                flxText(loc.ui("brain.empty.calm_subtitle"), 12, .regular, p.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            ])
            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            .flxPad(16)
            .craftElevatedCard(palette: p, cornerRadius: 12)
        }
        let primaryId = cfg.primaryEndpoint?.id
        var rows: [AnyView] = []
        for (idx, ep) in readyEndpoints.enumerated() {
            if idx > 0 { rows.append(flxDivider(p.hairline).flxPad(.horizontal, 14)) }
            rows.append(readyEngineRow(ep, isPrimary: primaryId == ep.id, vm: vm, loc: loc, p: p))
        }
        return flxVList(spacing: 0, rows).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    @inline(never)
    private static func readyEngineRow(
        _ ep: BrainEndpointEntry,
        isPrimary: Bool,
        vm: AppViewModel,
        loc: GlobalLocaleStore,
        p: FlxCraftPalette
    ) -> AnyView {
        let title = cleanBrandName(ep.displayName, provider: ep.provider)
        let subText: String = {
            switch ep.kind {
            case .localTool:
                if ep.isLocalOfflineCapable && !ep.models.isEmpty {
                    return loc.ui("brain.local.models_count", params: ["count": "\(ep.models.count)"])
                }
                return loc.ui("brain.local.logged_in")
            case .cloudApi:
                let mask = ep.accountSlots.first(where: { !$0.label.isEmpty })?.label
                return mask ?? loc.ui("brain.expose.ready")
            case .externalAgent:
                let gk = ep.externalGuardrail == .localConfirmRequired ? "confirm_local"
                    : (ep.externalGuardrail == .authorizedAuto ? "auto_allowed" : "qa_only")
                return loc.ui("brain.guardrail.\(gk)")
            }
        }()
        let fallbackSym = ep.kind == .localTool ? "terminal" : (ep.kind == .cloudApi ? "globe" : "cpu")
        let trailing: AnyView = isPrimary
            ? _bPill(loc.ui("brain.primary.badge"), p, h: 28)
            : CraftBorderedButton(title: loc.ui("brain.primary.set"), height: 28, horizontalPadding: 11, palette: p) {
                vm.setBrainPrimary(ep.id)
            }
        return _bh(12, [
            brainBrandBadge(ep.brandIconId, fallbackSymbol: fallbackSym, boxSize: 28, iconSize: 18, palette: p),
            _bv(2, [
                flxText(title, 14, .medium, p.textPrimary).flxLineLimit(1),
                flxText(subText, 11.5, .regular, p.textSecondary).flxLineLimit(1)
            ]),
            flxSpacer(8),
            trailing
        ]).flxPad(.horizontal, 14).flxFrame(height: 56)
    }

    // MARK: - Block 2: Single-Row Light Action Bar (Frameless)

    @inline(never)
    private static func singleActionBar(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let cfg = vm.brainState.config
        let isEmpty = (cfg.readyLocalTools + cfg.cloudEndpoints + cfg.externalAssistants).isEmpty
        let addBtn: AnyView = isEmpty
            ? CraftPrimaryButton(
                title: loc.ui("brain.add_model_btn"),
                height: 28, horizontalPadding: 12, fontSize: 12, palette: p
            ) {
                vm.brainState.addModelExpanded = true
                vm.brainState.notifyChange()
            }
            : CraftBorderedButton(
                title: loc.ui("brain.add_model_btn"),
                height: 28, horizontalPadding: 12, palette: p
            ) {
                vm.brainState.addModelExpanded = true
                vm.brainState.notifyChange()
            }
        return _bh(10, [
            addBtn,
            _flxPlainBtn(
                flxText(loc.ui("brain.scan_local_tools"), 12, .medium, p.textSecondary)
                    .flxPad(.horizontal, 8).flxFrame(height: 28)
            ) {
                vm.reloadBrainConfig()
            },
            flxSpacer(8),
            CraftBorderedButton(
                title: loc.ui("brain.share.action"),
                height: 28, horizontalPadding: 12, palette: p
            ) {
                vm.openBrainShareModal()
            }
        ])
    }

    // MARK: - Block 3: Bottom External Capabilities (MCP / CLI) Single Card

    @inline(never)
    private static func externalCapabilitiesCard(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        var rows: [AnyView] = [
            _bh(8, [
                brainBrandBadge("mcp", fallbackSymbol: "terminal", boxSize: 28, iconSize: 16, palette: p),
                flxText(loc.ui("brain.expose.title"), 13.5, .semibold, p.textPrimary).flxLineLimit(1),
                flxSpacer(6),
                _bh(6, [
                    CraftStatusDot(color: p.statusGreen, size: 6),
                    flxText(loc.ui("brain.expose.ready"), 11.5, .medium, p.textSecondary)
                ])
            ]),
            flxText(loc.ui("brain.expose.desc"), 12, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true),
            _bh(8, [
                CraftBorderedButton(
                    title: loc.ui(st.mcpCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_mcp"),
                    systemImage: st.mcpCopiedNotice ? "checkmark" : "doc.on.doc",
                    height: 28, horizontalPadding: 12, palette: p
                ) { copyExposeText(SovereignBrainConfig.mcpServerConfigJson, isMcp: true, vm: vm) },
                CraftBorderedButton(
                    title: loc.ui(st.cliCopiedNotice ? "brain.expose.copied" : "brain.expose.copy_cli"),
                    systemImage: st.cliCopiedNotice ? "checkmark" : "terminal",
                    height: 28, horizontalPadding: 12, palette: p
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

    // MARK: - `+ Add Model` Centered Modal (3 Categories Inside Modal Only)

    @inline(never)
    static func addModelModalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        let p = palette
        let tabBody: AnyView = st.activeTab == 0
            ? localToolsTab(vm: viewModel, loc: localeStore, p: p)
            : (st.activeTab == 1 ? cloudModelsTab(vm: viewModel, loc: localeStore, p: p) : externalAssistantsTab(vm: viewModel, loc: localeStore, p: p))
        let card = _bv(12, [
            _bh(8, [
                flxText(localeStore.ui("brain.add_modal_title"), 15, .semibold, p.textPrimary).flxTrack(-0.2),
                flxSpacer(),
                _flxPlainBtn(flxIcon("xmark", 12, .medium, p.textSecondary).flxFrame(width: 28, height: 28)) {
                    viewModel.brainState.addModelExpanded = false
                    viewModel.brainState.notifyChange()
                }
            ]),
            flxSegmented(
                labels: [localeStore.ui("brain.tabs.local"), localeStore.ui("brain.tabs.cloud"), localeStore.ui("brain.tabs.external")],
                selected: st.activeTab, palette: p, equalWidth: true
            ) { viewModel.brainState.activeTab = $0; viewModel.brainState.notifyChange() },
            flxScroll(.vertical, indicators: false, tabBody).flxFlexFrame(maxHeight: 360)
        ])
        .flxPad(18).flxFrame(width: 480)
        .craftElevatedCard(palette: p, cornerRadius: 16)

        return flxZList(alignment: .center, [
            Color.black.opacity(p.isDark ? 0.38 : 0.12)
                .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                .onTapGesture {
                    viewModel.brainState.addModelExpanded = false
                    viewModel.brainState.notifyChange()
                }.flxAny(),
            card
        ])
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
}
