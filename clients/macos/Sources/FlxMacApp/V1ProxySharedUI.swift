// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Shared V1 `flx-design.html` pure-neutral zero-shadow UI primitives (`0.5pt` Retina hairlines):
/// - `modeTintSwitch`, `primaryPlusButton`, `primaryPlusMenu`, `compactIconGroup`, `iconAction`
/// - `moreMenuButton`, `unifiedBar`, `unifiedSegMenu`, `rulePill`, `proxyTopControlPill`
@MainActor
enum V1SharedUI {
    /// Mode tint color for active proxy switch (Rule = green, Global = blue, Direct = dim neutral).
    @inline(never)
    static func proxyModeTint(_ mode: RoutingMode, palette p: FlxCraftPalette) -> Color {
        switch mode {
        case .rule: return p.statusGreen
        case .global: return p.statusBlue
        case .direct: return p.textTertiary
        }
    }

    /// `30x30` solid monochrome primary `+` button (`.plus-primary-btn` in `flx-design.html`).
    @inline(never)
    static func primaryPlusButton(
        help: String,
        palette p: FlxCraftPalette,
        disabled: Bool = false,
        action: @escaping () -> Void
    ) -> AnyView {
        _flxHoverState { hovered in
            _flxPlainBtn(
                flxActionIcon(.plus, size: 14, color: p.chipActiveText)
                    .flxFrame(width: 30, height: 30)
                    .craftBg(p.chipActiveFill.opacity(hovered ? 0.88 : 1.0), radius: 8)
                    .flxOpacity(disabled ? 0.35 : 1.0)
                    .flxShapeRR(8),
                action: action
            )
            .flxDisabled(disabled).flxHelp(help).flxA11yLabel(help)
        }
    }

    /// `30x30` solid monochrome primary `+` menu button.
    @inline(never)
    static func primaryPlusMenu(items: [FlxMenuItem], help: String, palette p: FlxCraftPalette) -> AnyView {
        _flxHoverState { hovered in
            flxMenu(
                items,
                label: flxActionIcon(.plus, size: 14, color: p.chipActiveText)
                    .flxFrame(width: 30, height: 30)
                    .craftBg(p.chipActiveFill.opacity(hovered ? 0.88 : 1.0), radius: 8)
                    .flxShapeRR(8),
                fixed: true,
                accessibilityLabel: help
            ).flxHelp(help)
        }
    }

    /// Compact `30pt` bordered icon button capsule (`.sub-top-actions` / `.rule-top-actions` in `flx-design.html`).
    @inline(never)
    static func compactIconGroup(_ items: [AnyView], palette p: FlxCraftPalette) -> AnyView {
        var row: [AnyView] = []
        for idx in items.indices {
            if idx > 0 { row.append(flxVDivider(p.hairline, height: 14)) }
            row.append(items[idx])
        }
        return flxHL(0, row)
            .flxFrame(height: 30)
            .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 8, lineWidth: 0.5)
    }

    @inline(never)
    private static func _iconCell(
        help: String,
        palette p: FlxCraftPalette,
        boxW: CGFloat,
        boxH: CGFloat,
        activeTint: Color?,
        disabled: Bool,
        action: @escaping () -> Void,
        glyph: @escaping (Color) -> AnyView
    ) -> AnyView {
        _flxHoverState { hovered in
            let fg: Color = activeTint ?? (hovered ? p.textPrimary : p.textSecondary)
            let bg: Color = activeTint.map { $0.opacity(p.isDark ? 0.14 : 0.10) } ?? (hovered ? p.rowHoverFill : .clear)
            return _flxPlainBtn(
                glyph(fg)
                    .flxFrame(width: boxW, height: boxH)
                    .craftBg(bg, radius: 6)
                    .flxOpacity(disabled ? 0.4 : 1.0)
                    .flxShapeRR(6),
                action: action
            )
            .flxDisabled(disabled).flxHelp(help).flxA11yLabel(help)
        }
    }

    @inline(never)
    static func iconAction(
        _ symbol: String,
        help: String,
        palette p: FlxCraftPalette,
        size: CGFloat = 12.5,
        boxW: CGFloat = 32,
        boxH: CGFloat = 28,
        activeTint: Color? = nil,
        disabled: Bool = false,
        action: @escaping () -> Void
    ) -> AnyView {
        _iconCell(help: help, palette: p, boxW: boxW, boxH: boxH, activeTint: activeTint, disabled: disabled, action: action) { fg in
            flxIcon(symbol, size, .regular, fg)
        }
    }

    @inline(never)
    static func actionIcon(
        _ kind: FlxActionIconKind,
        help: String,
        palette p: FlxCraftPalette,
        size: CGFloat = 14,
        boxW: CGFloat = 32,
        boxH: CGFloat = 28,
        activeTint: Color? = nil,
        disabled: Bool = false,
        action: @escaping () -> Void
    ) -> AnyView {
        _iconCell(help: help, palette: p, boxW: boxW, boxH: boxH, activeTint: activeTint, disabled: disabled, action: action) { fg in
            flxActionIcon(kind, size: size, color: fg)
        }
    }

    /// Pure-neutral monochrome circular ring spinner (exact `flx-design.html` `.flx-spinner`).
    @inline(never)
    static func monochromeSpinner(size: CGFloat = 12, lineWidth: CGFloat = 1.25, color: Color) -> AnyView {
        AnyView(
            TimelineView(.animation) { timeline in
                let angle = (timeline.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 0.72) / 0.72) * 360.0
                ZStack {
                    Circle().stroke(color.opacity(0.18), lineWidth: lineWidth)
                    Circle().trim(from: 0.0, to: 0.28)
                        .stroke(color, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                        .rotationEffect(.degrees(angle - 90))
                }
                .frame(width: size, height: size)
            }
        )
    }

    /// Individual hover-aware `⋯` menu trigger (supports native menu OR sleek monochrome `.pop-menu` popover).
    @inline(never)
    static func moreMenuButton(
        items: [FlxMenuItem],
        palette p: FlxCraftPalette,
        boxW: CGFloat = 34,
        boxH: CGFloat = 30,
        help: String = ""
    ) -> AnyView {
        _flxHoverState { hovered in
            let btn = flxMenu(
                items,
                label: flxActionIcon(.ellipsis, size: 14, color: hovered ? p.textPrimary : p.textSecondary)
                    .flxFrame(width: boxW, height: boxH)
                    .craftBg(hovered ? p.rowHoverFill : .clear, radius: 6)
                    .flxShapeRR(6),
                fixed: true,
                accessibilityLabel: help.isEmpty ? "…" : help
            )
            return help.isEmpty ? btn : btn.flxHelp(help)
        }
    }

    /// Sleek monochrome `.pop-menu` `⋯` popover trigger matching `flx-design.html`.
    @inline(never)
    static func morePopButton(
        entries: [V1PopEntry],
        palette p: FlxCraftPalette,
        boxW: CGFloat = 34,
        boxH: CGFloat = 30,
        minWidth: CGFloat = 132,
        help: String = ""
    ) -> AnyView {
        _flxHoverState { hovered in
            v1PopMenuButton(
                entries: entries,
                palette: p,
                minWidth: minWidth,
                accessibilityLabel: help.isEmpty ? "…" : help,
                help: help
            ) { isOpen in
                flxActionIcon(.ellipsis, size: 14, color: (hovered || isOpen) ? p.textPrimary : p.textSecondary)
                    .flxFrame(width: boxW, height: boxH)
                    .craftBg((hovered || isOpen) ? p.rowHoverFill : .clear, radius: 6)
                    .flxShapeRR(6)
            }
        }
    }

    /// Single connected `32pt` `unified-bar` (`[left | center | right]`) with physical 1px vertical dividers.
    @inline(never)
    static func unifiedBar(
        left: AnyView,
        center: AnyView,
        right: AnyView?,
        palette p: FlxCraftPalette,
        height: CGFloat = 32
    ) -> AnyView {
        let barBg: Color = p.isDark ? Color(hex: 0x121212) : p.cardSurface
        let vDiv = flxVDivider(p.hairline, height: max(14, height - 12))
        var cells: [AnyView] = [left, vDiv, center.flxFillWLead()]
        if let right { cells.append(vDiv); cells.append(right) }
        return flxHL(0, cells)
            .flxFrame(height: height)
            .craftBoxSurface(fill: barBg, border: p.borderStrong, radius: 8, lineWidth: 0.5)
    }

    /// Monochrome popover trigger segment inside `unified-bar` (`label ▾`).
    @inline(never)
    static func unifiedSegPopButton(
        label: String,
        entries: [V1PopEntry],
        palette p: FlxCraftPalette,
        minWidth: CGFloat = 160,
        height: CGFloat = 32
    ) -> AnyView {
        _flxHoverState { hovered in
            v1PopMenuButton(
                entries: entries,
                palette: p,
                minWidth: minWidth,
                accessibilityLabel: label
            ) { isOpen in
                flxH2(5, p.t(label, _fs(24, 1, 21, 1)), flxActionIcon(isOpen ? .chevDown : .chevRight, size: 11.5, color: (hovered || isOpen) ? p.textPrimary : p.textSecondary))
                    .flxPadH(10).flxFrame(height: height)
                    .craftBg((hovered || isOpen) ? p.rowHoverFill : .clear, radius: 6)
                    .flxShapeRR(6)
            }
        }
    }

    /// Segment menu button inside `unified-bar` (`label ▾`).
    @inline(never)
    static func unifiedSegMenu(
        label: String,
        items: [FlxMenuItem],
        palette p: FlxCraftPalette,
        height: CGFloat = 32,
        allowShrink: Bool = false
    ) -> AnyView {
        _flxHoverState { hovered in
            flxMenu(
                items,
                label: flxH2(5, p.t(label, _fs(24, 1, 21, 1)).flxLineLimit(1, trunc: .tail), flxActionIcon(.chevRight, size: 11.5, color: p.textSecondary))
                    .flxPadH(10).flxFrame(height: height)
                    .craftBg(hovered ? p.rowHoverFill : .clear, radius: 6)
                    .flxShapeRR(6),
                fixed: !allowShrink,
                accessibilityLabel: label
            )
        }
    }

    /// Inline `.rule-pill` (`• 代理 · 出口` / `• 直连` / `• 拦截`) matching `flx-design.html`.
    @inline(never)
    static func rulePill(
        action: String,
        exitLabel: String?,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        disabled: Bool = false,
        onTap: @escaping () -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let dotColor: Color = action == "direct" ? p.statusGreen : (action == "block" ? p.statusRed : p.statusBlue)
        let actionText: String = L(action == "direct" ? "直连" : (action == "block" ? "拦截" : "代理"))
        var parts: [AnyView] = [CraftStatusDot(color: dotColor, size: 5.5), p.t(actionText, _fs(23, 0, 22, 1))]
        if let ex = exitLabel, !ex.isEmpty {
            parts.append(p.t("·", _fs(22, 0, 23)).flxOpacity(0.5))
            parts.append(p.t(ex, _fs(23, 0, 23, 1)))
        }
        return _flxHoverState { hovered in
            _flxPlainBtn(
                flxHL(5, parts).flxPadH(7).flxFrame(height: 22)
                    .craftBg(hovered ? p.rowHoverFill : .clear, radius: 6).flxShapeRR(6),
                action: onTap
            ).flxDisabled(disabled).flxHelp(L("点击修改连接方式与使用节点"))
        }
    }

    /// Top centered `renderProxyTopControl()` pill (`[switch | 规则 ▾ | 自动 · 香港 01 ▾]`) on Proxy page.
    @inline(never)
    static func proxyTopControlPill(
        viewModel: AppViewModel,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let hasNodes = !viewModel.routableUserNodes.isEmpty
        let barBg: Color = p.isDark ? Color(hex: 0x121212) : p.cardSurface
        let vDiv = flxVDivider(p.hairline, height: 16)
        guard hasNodes else {
            return flxH3(0,
                CraftToggleSwitch(isOn: false, activeColor: p.accent, palette: p, compact: true, disabled: true, modeTint: p.statusGreen) { _ in }.flxPadH(9),
                vDiv,
                p.t(L("未配置节点"), _fs(23, 0, 22, 1)).flxPadH(10)
            )
            .flxFrame(height: 32)
            .craftBoxSurface(fill: barBg, border: p.borderStrong, radius: 8, lineWidth: 0.5)
            .flxOpacity(0.72)
        }
        let isOn = viewModel.isProtectedActive
        let curMode = viewModel.status?.mode ?? .rule
        let tint = proxyModeTint(curMode, palette: p)
        let modeText: String = isOn ? localeStore.ui("home.mode.\(curMode.rawValue)") : L("已关闭")
        let modeItems: [FlxMenuItem] = RoutingMode.allCases.map { m in
            .item(localeStore.ui("home.mode.\(m.rawValue)"), icon: (isOn && m == curMode) ? "checkmark" : nil) {
                flxTask { await viewModel.setMode(m) }
            }
        }
        let exitLabel = viewModel.homeExitDisplayName()
        var exitItems: [FlxMenuItem] = [
            .item(L("自动最优"), icon: (viewModel.status?.selectedOutbound ?? "auto:fastest").hasPrefix("auto:") ? "checkmark" : nil) {
                flxTask { await viewModel.selectNode("auto:fastest") }
            }
        ]
        if !viewModel.routableUserNodes.isEmpty {
            exitItems.append(.divider)
            for node in viewModel.routableUserNodes.prefix(10) {
                exitItems.append(.item(viewModel.humanizedNodeLabel(node), icon: viewModel.status?.selectedOutbound == node.name ? "checkmark" : nil) {
                    flxTask { await viewModel.selectNode(node.name) }
                })
            }
        }
        let sw = CraftToggleSwitch(
            isOn: viewModel.isSysProxyEnabled,
            activeColor: p.accent,
            palette: p,
            compact: true,
            disabled: viewModel.isTogglingSysProxy,
            modeTint: tint,
            accessibilityLabel: localeStore.ui(_Uk.help_master_switch)
        ) { viewModel.requestHeroMasterSwitchFromUI($0) }.flxPadH(9)
        let modeBtn = unifiedSegMenu(label: modeText, items: modeItems, palette: p, height: 32).flxOpacity(isOn ? 1.0 : 0.68)
        let exitBtn = unifiedSegMenu(label: exitLabel, items: exitItems, palette: p, height: 32, allowShrink: true).flxOpacity(curMode == .direct ? 0.5 : 1.0)
        return flxH5(0, sw, vDiv, modeBtn, vDiv, exitBtn)
            .flxFrame(height: 32)
            .craftBoxSurface(fill: barBg, border: p.borderStrong, radius: 8, lineWidth: 0.5)
    }
}
