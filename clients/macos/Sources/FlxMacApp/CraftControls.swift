// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

private struct _FlxSwitchVisualView: View {
    @Environment(\.displayScale) private var displayScale
    let isOn: Bool
    let trackW: CGFloat
    let trackH: CGFloat
    let knob: CGFloat
    let inset: CGFloat
    let resolvedTrack: Color
    let trackStroke: Color
    let resolvedKnob: Color
    let knobRim: Color
    let disabled: Bool

    var body: some View {
        let px: CGFloat = 1.0 / max(displayScale, 1.0)
        let optical = flxHairlineOpticalScale(displayScale)
        ZStack(alignment: isOn ? .trailing : .leading) {
            Capsule(style: .circular)
                .fill(resolvedTrack)
                .overlay { Capsule(style: .circular).strokeBorder(trackStroke.opacity(optical), lineWidth: px) }
                .frame(width: trackW, height: trackH)
            Circle()
                .fill(resolvedKnob)
                .overlay { Circle().strokeBorder(knobRim.opacity(optical), lineWidth: px) }
                .frame(width: knob, height: knob)
                .padding(inset)
        }
        .animation(.easeInOut(duration: 0.15), value: isOn)
        .opacity(disabled ? 0.52 : 1.0)
        .contentShape(Capsule(style: .circular))
    }
}

/// Pure-neutral V1 toggle switch (ZERO shadows, physical 1px hairline OFF trough):
/// - Dark ON: `#F5F5F5` track + `#101010` circular knob; Dark OFF: `#131313` track + `white@0.15` border + soft knob
/// - Light ON: `#111111` track + `#FFFFFF` circular knob; Light OFF: `black@0.08` track + `black@0.12` border + `#FFFFFF` knob with crisp rim
@inline(never)
func CraftToggleSwitch(
    isOn: Bool,
    activeColor: Color,
    palette: FlxCraftPalette,
    compact: Bool = false,
    disabled: Bool = false,
    modeTint: Color? = nil,
    accessibilityLabel: String = "",
    onToggle: @escaping (Bool) -> Void
) -> AnyView {
    let _ = activeColor
    let trackW: CGFloat = compact ? 28 : 34
    let trackH: CGFloat = compact ? 16 : 19
    let knob: CGFloat = compact ? 12 : 13
    let inset: CGFloat = compact ? 2 : 3
    let trackFill: Color = isOn ? palette.accent : palette.trackFill
    let knobColor: Color = isOn
        ? palette.textOnAccent
        : (palette.isDark ? Color(hex: 0xB2B2B2) : Color.white)
    let resolvedTrack: Color = (isOn && modeTint != nil) ? (modeTint ?? trackFill) : trackFill
    let resolvedKnob: Color = (isOn && modeTint != nil) ? Color.white : knobColor
    let trackStroke: Color = isOn ? .clear : palette.trackBorder
    let knobRim: Color = (!isOn && !palette.isDark) ? Color.black.opacity(0.14) : .clear
    let visual = AnyView(_FlxSwitchVisualView(
        isOn: isOn,
        trackW: trackW,
        trackH: trackH,
        knob: knob,
        inset: inset,
        resolvedTrack: resolvedTrack,
        trackStroke: trackStroke,
        resolvedKnob: resolvedKnob,
        knobRim: knobRim,
        disabled: disabled
    ))
    if disabled {
        return visual.flxA11yToggle(accessibilityLabel, isOn: isOn)
    }
    return _flxPlainBtn(visual) { onToggle(!isOn) }
        .flxA11yToggle(accessibilityLabel, isOn: isOn)
}

/// Non-generic V1 segmented control (ZERO shadows, physical 1px display-scale hairlines):
/// - Trough: `palette.trackFill` + crisp `palette.trackBorder`
/// - Active pill: `#2C2C2C` in dark (`white@0.14` hairline) / `#FFFFFF` in light (`black@0.14` hairline)
@MainActor @inline(never)
func flxSegmented(
    labels: [String],
    selected: Int,
    helps: [String] = [],
    palette: FlxCraftPalette,
    compact: Bool = false,
    equalWidth: Bool = false,
    onSelect: @escaping (Int) -> Void
) -> AnyView {
    let resolvedHelps = helps.count == labels.count ? helps : Array(repeating: "", count: labels.count)
    let segBorder = palette.isDark ? Color.white.opacity(0.14) : Color.black.opacity(0.14)
    return _flxIntState(-1) { st in
        let hoveredIdx = st.wrappedValue
        return flxHList(spacing: 2, labels.indices.map { idx in
            let isSelected = (idx == selected)
            let isHovered = (hoveredIdx == idx)
            let pillContent = flxFitText(
                labels[idx],
                size: compact ? 11.5 : 12,
                weight: isSelected ? .medium : .regular,
                color: isSelected ? palette.textPrimary : (isHovered ? palette.textPrimary : palette.textSecondary),
                minScale: equalWidth ? 0.8 : 1.0,
                fixedH: !equalWidth
            )
                .flxPadH(compact ? 9 : 11)
                .flxFlexFrame(maxWidth: equalWidth ? .infinity : nil)
                .flxFrame(height: compact ? 22 : 24)
            let styledPill: AnyView = isSelected
                ? pillContent.craftBoxSurface(fill: palette.thumbFill, border: segBorder, radius: 6, lineWidth: 0.5)
                : pillContent.craftBg(isHovered ? palette.rowHoverFill : .clear, radius: 6)
            return _flxPlainBtn(styledPill.flxShapeRR(6)) { if !isSelected { onSelect(idx) } }
                .flxHelp(resolvedHelps[idx])
                .flxHover { hovering in
                    st.wrappedValue = hovering ? idx : (st.wrappedValue == idx ? -1 : st.wrappedValue)
                }
        })
        .flxPad(compact ? 2.5 : 3)
        .craftBoxSurface(
            fill: palette.trackFill,
            border: palette.isDark ? palette.trackBorder : Color.black.opacity(0.09),
            radius: compact ? 7.5 : 8,
            lineWidth: 0.5
        )
    }
}

/// Localized tooltip for quick theme switcher controls (`主题：系统` / `Theme: System` / `テーマ：システム`).
@MainActor @inline(never)
func flxThemeTooltip(_ pref: ThemePreference, localeStore: GlobalLocaleStore) -> String {
    let key: String
    switch pref {
    case .system: key = "系统"
    case .light: key = "浅色"
    case .dark: key = "深色"
    }
    return V1Copy.f(localeStore, "主题：{0}", V1Copy.t(localeStore, key))
}

@inline(__always)
func flxNextThemePreference(_ pref: ThemePreference) -> ThemePreference {
    switch pref {
    case .system: return .light
    case .light: return .dark
    case .dark: return .system
    }
}

/// Compact 3-icon pure-neutral theme segmented pill matching `.sb-theme-seg` in `flx-design.html`:
/// - Expanded sidebar: full-width, `buttonHeight: 24` (`28pt` total)
/// - Menubar footer: `width: 92`, `buttonHeight: 22` (`26pt` total)
@MainActor @inline(never)
func flxThemeSegmentedPill(
    selected: ThemePreference,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    buttonHeight: CGFloat = 24,
    onSelect: @escaping (ThemePreference) -> Void
) -> AnyView {
    let opts = ThemePreference.allCases
    let activeBorder = palette.isDark ? Color.white.opacity(0.12) : Color.black.opacity(0.09)
    let activeFg = palette.isDark ? Color.white : Color(hex: 0x111111)
    return _flxIntState(-1) { st in
        let hoveredIdx = st.wrappedValue
        return flxHList(spacing: 2, opts.indices.map { idx in
            let pref = opts[idx]
            let isSelected = (pref == selected)
            let isHovered = (hoveredIdx == idx)
            let fg: Color = isSelected ? activeFg : (isHovered ? palette.textPrimary : palette.textSecondary)
            let tip = flxThemeTooltip(pref, localeStore: localeStore)
            let cell = flxThemeModeIcon(pref, size: 13.5, strokeWidth: 1.30, color: fg)
                .flxFlexFrame(maxWidth: .infinity)
                .flxFrame(height: buttonHeight)
            let styled: AnyView = isSelected
                ? cell.craftBoxSurface(fill: palette.thumbFill, border: activeBorder, radius: 5, lineWidth: 0.5)
                : cell
            return _flxPlainBtn(styled.flxShapeRR(5)) { if !isSelected { onSelect(pref) } }
                .flxA11yLabel(tip)
                .flxHelp(tip)
                .flxHover { hovering in
                    st.wrappedValue = hovering ? idx : (st.wrappedValue == idx ? -1 : st.wrappedValue)
                }
        })
        .flxPad(2)
        .craftBoxSurface(fill: palette.trackFill, border: palette.trackBorder, radius: 7, lineWidth: 0.5)
    }
}

@inline(__always) func _bf(_ h: Int = 28, _ px: Int = 12, _ fs2: Int = 24, _ dest: Bool = false, _ dis: Bool = false) -> Int {
    (h << 16) | (px << 9) | (fs2 << 2) | (dest ? 2 : 0) | (dis ? 1 : 0)
}

extension FlxCraftPalette {
    @MainActor @inline(never)
    func _mkBtn(_ pri: Bool, _ title: String, _ ic: String?, _ badge: String?, _ f: Int, _ act: @escaping () -> Void) -> AnyView {
        let destructive = (f & 2) != 0
        let height = CGFloat(f >> 16)
        let horizontalPadding = CGFloat((f >> 9) & 0x7F)
        let fontSize = CGFloat((f >> 2) & 0x7F) * 0.5
        let disabled = (f & 1) != 0
        let palette = self
        return _flxHoverState { isHovered in
            if pri {
                let priFg: Color = disabled
                    ? (palette.isDark ? Color(hex: 0x8A8A8A) : Color(hex: 0x8C8C8C))
                    : palette.textOnAccent
                let priBg: Color = disabled
                    ? (palette.isDark ? Color(hex: 0x262626) : Color(hex: 0xEDEDED))
                    : (isHovered ? palette.accentHover : palette.accent)
                let priBorder: Color = disabled
                    ? (palette.isDark ? Color.white.opacity(0.09) : Color.black.opacity(0.14))
                    : .clear
                var items: [AnyView] = []
                if let ic { items.append(flxIcon(ic, fontSize - 1, .medium, priFg)) }
                items.append(flxText(title, fontSize, .medium, priFg).flxLineLimit(1).flxNoWrap())
                if let badge {
                    items.append(flxText(badge, 10, .medium, priFg.opacity(0.82), .monospaced)
                        .flxPadH(4.5).flxFrame(height: 16).craftBg(priFg.opacity(0.16), radius: 4).ltrTechnicalField())
                }
                return _flxPlainBtn(
                    flxHList(spacing: 6, items)
                        .flxPadH(horizontalPadding).flxFrame(height: height)
                        .craftBoxSurface(fill: priBg, border: priBorder, radius: 7)
                        .flxShapeRR(7),
                    action: act
                ).flxDisabled(disabled).flxA11yLabel(title)
            }
            let fg: Color = disabled
                ? (palette.isDark ? palette.textTertiary : Color(hex: 0x737373))
                : (destructive ? (isHovered ? palette.statusRed : palette.textSecondary) : palette.textPrimary)
            let iconFg: Color = disabled ? fg : (destructive ? fg : palette.textSecondary)
            let bg: Color = disabled
                ? (palette.isDark ? palette.cardSurface.opacity(0.75) : Color(hex: 0xF7F7F7))
                : (isHovered ? palette.btnHover : palette.btnBg)
            let borderColor: Color = disabled
                ? (palette.isDark ? palette.cardBorder.opacity(0.85) : Color.black.opacity(0.16))
                : palette.btnBorder
            var items: [AnyView] = []
            if let ic { items.append(flxIcon(ic, 12, .regular, iconFg)) }
            items.append(flxText(title, 12, .medium, fg).flxLineLimit(1).flxNoWrap())
            return _flxPlainBtn(
                flxHList(spacing: 6, items)
                    .flxPadH(horizontalPadding).flxFrame(height: height)
                    .craftBoxSurface(fill: bg, border: borderColor, radius: 7)
                    .flxShapeRR(7),
                action: act
            ).flxDisabled(disabled).flxA11yLabel(title)
        }
    }
    @MainActor @inline(never) func b(_ t: String, _ ic: String? = nil, _ f: Int = _bf(), _ act: @escaping () -> Void) -> AnyView { _mkBtn(false, t, ic, nil, f, act) }
    @MainActor @inline(never) func bt(_ t: String, _ ic: String? = nil, _ f: Int = _bf(), _ op: @escaping @MainActor () async -> Void) -> AnyView { _mkBtn(false, t, ic, nil, f) { flxTask(op) } }
    @MainActor @inline(never) func pb(_ t: String, _ ic: String? = nil, _ f: Int = _bf(32, 14, 25), _ act: @escaping () -> Void) -> AnyView { _mkBtn(true, t, ic, nil, f, act) }
    @MainActor @inline(never) func pbt(_ t: String, _ ic: String? = nil, _ f: Int = _bf(32, 14, 25), _ op: @escaping @MainActor () async -> Void) -> AnyView { _mkBtn(true, t, ic, nil, f) { flxTask(op) } }
    @MainActor @inline(never) func ub(_ loc: GlobalLocaleStore, _ k: String, _ ic: String? = nil, _ f: Int = _bf(), _ act: @escaping () -> Void) -> AnyView { _mkBtn(false, loc.ui(k), ic, nil, f, act) }
    @MainActor @inline(never) func ubt(_ loc: GlobalLocaleStore, _ k: String, _ ic: String? = nil, _ f: Int = _bf(), _ op: @escaping @MainActor () async -> Void) -> AnyView { _mkBtn(false, loc.ui(k), ic, nil, f) { flxTask(op) } }
    @MainActor @inline(never) func upb(_ loc: GlobalLocaleStore, _ k: String, _ ic: String? = nil, _ f: Int = _bf(32, 14, 25), _ act: @escaping () -> Void) -> AnyView { _mkBtn(true, loc.ui(k), ic, nil, f, act) }
    @MainActor @inline(never) func upbt(_ loc: GlobalLocaleStore, _ k: String, _ ic: String? = nil, _ f: Int = _bf(32, 14, 25), _ op: @escaping @MainActor () async -> Void) -> AnyView { _mkBtn(true, loc.ui(k), ic, nil, f) { flxTask(op) } }
    @MainActor @inline(never) func ub(_ loc: GlobalLocaleStore, _ id: Int, _ ic: String? = nil, _ f: Int = _bf(), _ act: @escaping () -> Void) -> AnyView { _mkBtn(false, loc.ui(id), ic, nil, f, act) }
    @MainActor @inline(never) func ubt(_ loc: GlobalLocaleStore, _ id: Int, _ ic: String? = nil, _ f: Int = _bf(), _ op: @escaping @MainActor () async -> Void) -> AnyView { _mkBtn(false, loc.ui(id), ic, nil, f) { flxTask(op) } }
    @MainActor @inline(never) func upb(_ loc: GlobalLocaleStore, _ id: Int, _ ic: String? = nil, _ f: Int = _bf(32, 14, 25), _ act: @escaping () -> Void) -> AnyView { _mkBtn(true, loc.ui(id), ic, nil, f, act) }
    @MainActor @inline(never) func upbt(_ loc: GlobalLocaleStore, _ id: Int, _ ic: String? = nil, _ f: Int = _bf(32, 14, 25), _ op: @escaping @MainActor () async -> Void) -> AnyView { _mkBtn(true, loc.ui(id), ic, nil, f) { flxTask(op) } }
}

/// Crisp light-bordered secondary button (`height: 28`, concentric `cornerRadius: 8`, `0.5 pt` border, `>= 12 pt` horizontal padding).
@MainActor @inline(never)
func CraftBorderedButton(
    title: String,
    height: CGFloat = 28,
    horizontalPadding: CGFloat = 12,
    palette: FlxCraftPalette,
    action: @escaping () -> Void
) -> AnyView {
    palette._mkBtn(false, title, nil, nil, _bf(Int(height), Int(horizontalPadding), 24, false, false), action)
}

@MainActor @inline(never)
func CraftBorderedButton(
    title: String,
    systemImage: String? = nil,
    destructive: Bool = false,
    height: CGFloat = 28,
    horizontalPadding: CGFloat = 12,
    palette: FlxCraftPalette,
    disabled: Bool = false,
    action: @escaping () -> Void
) -> AnyView {
    palette._mkBtn(false, title, systemImage, nil, _bf(Int(height), Int(horizontalPadding), 24, destructive, disabled), action)
}

/// Strategy B high-contrast monochrome primary button (`#141414` / `#FFFFFF` in light; `#EFEFEF` / `#0A0A0A` in dark).
@MainActor @inline(never)
func CraftPrimaryButton(
    title: String,
    systemImage: String? = nil,
    shortcutBadge: String? = nil,
    height: CGFloat = 32,
    horizontalPadding: CGFloat = 14,
    fontSize: CGFloat = 12.5,
    palette: FlxCraftPalette,
    disabled: Bool = false,
    action: @escaping () -> Void
) -> AnyView {
    palette._mkBtn(true, title, systemImage, shortcutBadge, _bf(Int(height), Int(horizontalPadding), Int(fontSize * 2), false, disabled), action)
}

/// Draggable `0.5 pt` vertical hairline divider with `0 px` adjacent panel gap:
/// the `8 pt` transparent drag hot-zone sits in a centered overlay (`.zIndex(10)`)
/// so it NEVER pushes adjacent panels apart or exposes any background seam.
@MainActor @inline(never)
func CraftResizableSplitDivider(
    width: Binding<CGFloat>,
    minWidth: CGFloat = 220,
    maxWidth: CGFloat = 340,
    palette: FlxCraftPalette
) -> AnyView {
    _flxIntState(0) { st in
        let isHovering = (st.wrappedValue & 1) != 0
        let dragStartEnc = st.wrappedValue >> 2
        return flxVDivider(palette.hairline)
            .overlay {
                ZStack {
                    Color.clear
                    if isHovering { Rectangle().fill(palette.accent.opacity(0.45)).frame(width: 1.5) }
                }
                .frame(width: 8).frame(maxHeight: .infinity).contentShape(Rectangle())
                .flxCursor(.resizeLeftRight)
                .onHover { hovering in
                    _flxSetBit(st, 1, hovering)
                }
                .gesture(
                    DragGesture(minimumDistance: 1, coordinateSpace: .global)
                        .onChanged { value in
                            let startW: CGFloat
                            if dragStartEnc == 0 {
                                startW = width.wrappedValue
                                st.wrappedValue = (st.wrappedValue & 3) | (Int((startW * 10).rounded()) << 2)
                            } else {
                                startW = CGFloat(dragStartEnc) / 10.0
                            }
                            width.wrappedValue = min(maxWidth, max(minWidth, startW + value.translation.width))
                        }
                        .onEnded { _ in st.wrappedValue &= 3 }
                )
            }
            .zIndex(10)
            .onDisappear { _flxSetBit(st, 1, false) }
            .flxAny()
    }
}

/// Shared non-generic horizontal `ViewThatFits` kernel (avoids per-callsite generic metadata bloat).
@inline(never)
func flxFitH(_ wide: AnyView, _ narrow: AnyView) -> AnyView {
    AnyView(ViewThatFits(in: .horizontal) { wide; narrow })
}

/// Shared non-generic single-line tail-truncating text with optional `minimumScaleFactor`.
@inline(never)
func flxFitText(
    _ text: String,
    size: CGFloat,
    weight: Font.Weight,
    color: Color,
    minScale: CGFloat = 1.0,
    fixedH: Bool = false
) -> AnyView {
    let base = Text(text)
        .font(flxFont(size, weight))
        .foregroundColor(color)
        .lineLimit(1)
        .truncationMode(.tail)
        .minimumScaleFactor(minScale)
    return fixedH ? AnyView(base.fixedSize(horizontal: true, vertical: false)) : AnyView(base)
}
