// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

extension SolidTheme {
    var nsAppearanceName: NSAppearance.Name { colorScheme == .light ? .aqua : .darkAqua }
    var nsAppearance: NSAppearance? { NSAppearance(named: nsAppearanceName) }
}

extension ThemePreference {
    var preferredColorScheme: ColorScheme? {
        self == .system ? nil : (self == .light ? .light : .dark)
    }
    var windowAppearance: NSAppearance? {
        self == .system ? nil : (self == .light ? SolidTheme.light.nsAppearance : SolidTheme.dark.nsAppearance)
    }
}

/// Apple/Linear Swiss-Minimalist dual-theme (`0.5pt` Retina hairlines):
/// - Dark ("left slightly lighter, right deeper obsidian", ZERO shadows): `#131313` sidebar, `#0A0A0A` canvas, `#171717` cards, `#111111` expand
/// - Light ("softly recessed sidebar, airy luminous canvas"): `#F3F3F5` sidebar, `#FAFAFB` canvas, `#FFFFFF` cards (+ featherlight `0 1px 2px rgba(0,0,0,0.038)`), `#F7F7F9` expand
final class FlxCraftPalette {
    let isDark: Bool
    let stageNSColor: NSColor
    let borderStrong: Color
    let trackBorder: Color
    let statusBlue: Color
    let btnBg: Color
    let btnHover: Color
    let btnBorder: Color
    private let c: [Color]

    private init(
        isDark: Bool, rail: Color, listColumn: Color, stage: Color, stageNSColor: NSColor,
        cardSurface: Color, cardSecondary: Color, cardBorder: Color, borderStrong: Color, hairline: Color,
        rowSelectedFill: Color, rowHoverFill: Color, inputFill: Color,
        chipInactiveFill: Color, chipActiveFill: Color, chipActiveText: Color,
        sidebarSelectedFill: Color, sidebarSelectedText: Color,
        tileSelectedFill: Color, tileSelectedBorder: Color,
        badgeFill: Color, badgeBorder: Color, trackFill: Color, trackBorder: Color, thumbFill: Color,
        btnBg: Color, btnHover: Color, btnBorder: Color,
        textPrimary: Color, textSecondary: Color, textTertiary: Color, neutralMeta: Color,
        accent: Color, accentHover: Color, textOnAccent: Color,
        statusGreen: Color, statusBlue: Color, statusAmber: Color, statusRed: Color, timeoutText: Color,
        chartStroke: Color, popoverSurface: Color
    ) {
        self.isDark = isDark
        self.stageNSColor = stageNSColor
        self.borderStrong = borderStrong
        self.trackBorder = trackBorder
        self.statusBlue = statusBlue
        self.btnBg = btnBg
        self.btnHover = btnHover
        self.btnBorder = btnBorder
        self.c = [
            rail, listColumn, stage, cardSurface, cardSecondary, cardBorder, hairline,
            rowSelectedFill, rowHoverFill, inputFill, chipInactiveFill, chipActiveFill, chipActiveText,
            sidebarSelectedFill, sidebarSelectedText, tileSelectedFill, tileSelectedBorder,
            badgeFill, badgeBorder, trackFill, thumbFill, textPrimary, textSecondary, textTertiary,
            neutralMeta, accent, accentHover, textOnAccent, statusGreen, statusAmber, statusRed,
            timeoutText, chartStroke, popoverSurface
        ]
    }

    @inline(never) func _at(_ i: Int) -> Color { c[i] }
    var rail: Color { _at(0) }; var listColumn: Color { _at(1) }; var stage: Color { _at(2) }
    var cardSurface: Color { _at(3) }; var cardSecondary: Color { _at(4) }; var cardBorder: Color { _at(5) }
    var hairline: Color { _at(6) }; var rowSelectedFill: Color { _at(7) }; var rowHoverFill: Color { _at(8) }
    var inputFill: Color { _at(9) }; var chipInactiveFill: Color { _at(10) }; var chipActiveFill: Color { _at(11) }
    var chipActiveText: Color { _at(12) }; var sidebarSelectedFill: Color { _at(13) }; var sidebarSelectedText: Color { _at(14) }
    var tileSelectedFill: Color { _at(15) }; var tileSelectedBorder: Color { _at(16) }; var badgeFill: Color { _at(17) }
    var badgeBorder: Color { _at(18) }; var trackFill: Color { _at(19) }; var thumbFill: Color { _at(20) }
    var textPrimary: Color { _at(21) }; var textSecondary: Color { _at(22) }; var textTertiary: Color { _at(23) }
    var neutralMeta: Color { _at(24) }; var accent: Color { _at(25) }; var accentHover: Color { _at(26) }
    var textOnAccent: Color { _at(27) }; var statusGreen: Color { _at(28) }; var statusAmber: Color { _at(29) }
    var statusRed: Color { _at(30) }; var timeoutText: Color { _at(31) }; var chartStroke: Color { _at(32) }
    var popoverSurface: Color { _at(33) }

    @inline(never) private static func _weight(_ w: Int) -> Font.Weight {
        switch w {
        case 1: return .medium
        case 2: return .semibold
        case 3: return .bold
        case 4: return .light
        default: return .regular
        }
    }

    /// Packed typography/icon/surface builders (`style = (flags << 17) | (sizeX2 << 10) | (weight << 6) | colorSlot`).
    /// Flags: `1 = lineLimit(1)`, `2 = wrap`, `4 = ltr`, `8 = noWrap`.
    @inline(never) private static func _fl(_ v: AnyView, _ st: Int) -> AnyView {
        let f = st >> 17
        guard f != 0 else { return v }
        var r = v
        if (f & 1) != 0 { r = _flxLineN(r, 1) }
        if (f & 2) != 0 { r = _flxWrap(r) }
        if (f & 4) != 0 { r = _flxLtrTechnical(r) }
        if (f & 8) != 0 { r = _flxNoWrap(r) }
        return r
    }
    @inline(never) func t(_ text: String, _ st: Int) -> AnyView {
        Self._fl(flxText(text, CGFloat((st >> 10) & 0x7F) * 0.5, Self._weight((st >> 6) & 0xF), c[st & 0x3F]), st)
    }
    @inline(never) func n(_ text: String, _ st: Int) -> AnyView {
        Self._fl(flxNumericText(text, CGFloat((st >> 10) & 0x7F) * 0.5, Self._weight((st >> 6) & 0xF), c[st & 0x3F]), st)
    }
    @inline(never) func m(_ text: String, _ st: Int) -> AnyView {
        Self._fl(flxText(text, CGFloat((st >> 10) & 0x7F) * 0.5, Self._weight((st >> 6) & 0xF), c[st & 0x3F], .monospaced), st)
    }
    @MainActor @inline(never) func u(_ loc: GlobalLocaleStore, _ key: String, _ st: Int) -> AnyView {
        t(loc.ui(key), st)
    }
    @MainActor @inline(never) func u(_ loc: GlobalLocaleStore, _ id: Int, _ st: Int) -> AnyView {
        t(loc.ui(id), st)
    }
    @inline(never) func ic(_ name: String, _ st: Int) -> AnyView {
        flxIcon(name, CGFloat((st >> 10) & 0x7F) * 0.5, Self._weight((st >> 6) & 0xF), c[st & 0x3F])
    }
    @inline(never) func div() -> AnyView { flxDivider(c[6]) }
    @inline(never) func dot(_ ci: Int, _ sz: CGFloat = 6) -> AnyView { CraftStatusDot(color: c[ci], size: sz) }
    @inline(never) func box(_ v: AnyView, _ f: Int, _ b: Int, _ r: CGFloat) -> AnyView {
        // Composite light-mode inputFill over white (`#F5F5F7`) so
        // single-line text fields look uniform on both `#FFFFFF` cards and `#FAFAFB` modals.
        let fill: Color = (!isDark && f == 9) ? Color(hex: 0xF5F5F7) : c[f]
        return _flxBox05(v, fill: fill, border: b < 0 ? .clear : c[b], radius: r)
    }
    @inline(never) func bg(_ v: AnyView, _ f: Int, _ r: CGFloat) -> AnyView {
        _flxBg(v, fill: c[f], radius: r)
    }
    @inline(never) func card(_ v: AnyView, _ h: CGFloat = 0, _ vert: CGFloat = 0) -> AnyView {
        _flxCard12((h != 0 || vert != 0) ? _flxPadHV(v, h, vert) : v, palette: self)
    }
    @inline(never) func pill(_ v: AnyView, _ h: CGFloat, _ px: CGFloat, _ f: Int, _ b: Int, _ r: CGFloat) -> AnyView {
        box(_flxH(_flxPadH(v, px), h), f, b, r)
    }

    static let dark = FlxCraftPalette(
        isDark: true,
        rail: Color(hex: 0x131313),
        listColumn: Color(hex: 0x111111),
        stage: Color(hex: 0x0A0A0A),
        stageNSColor: NSColor(srgbRed: 10 / 255, green: 10 / 255, blue: 10 / 255, alpha: 1),
        cardSurface: Color(hex: 0x171717),
        cardSecondary: Color(hex: 0x111111),
        cardBorder: Color.white.opacity(0.15),
        borderStrong: Color.white.opacity(0.25),
        hairline: Color.white.opacity(0.15),
        rowSelectedFill: Color(hex: 0x222222),
        rowHoverFill: Color.white.opacity(0.055),
        inputFill: Color(hex: 0x0A0A0A),
        chipInactiveFill: Color(hex: 0x242424),
        chipActiveFill: Color(hex: 0xF5F5F5),
        chipActiveText: Color(hex: 0x101010),
        sidebarSelectedFill: Color(hex: 0x272727),
        sidebarSelectedText: Color(hex: 0xF5F5F5),
        tileSelectedFill: Color(hex: 0x222222),
        tileSelectedBorder: Color.white.opacity(0.15),
        badgeFill: Color(hex: 0x242424), badgeBorder: Color.white.opacity(0.15),
        trackFill: Color(hex: 0x131313),
        trackBorder: Color.white.opacity(0.12),
        thumbFill: Color(hex: 0x2C2C2C),
        btnBg: Color(hex: 0x242424),
        btnHover: Color(hex: 0x2E2E2E),
        btnBorder: Color.white.opacity(0.25),
        textPrimary: Color(hex: 0xF5F5F5),
        textSecondary: Color(hex: 0xB2B2B2),
        textTertiary: Color(hex: 0x8C8C8C),
        neutralMeta: Color(hex: 0x8C8C8C),
        accent: Color(hex: 0xF5F5F5),
        accentHover: Color(hex: 0xFFFFFF),
        textOnAccent: Color(hex: 0x101010),
        statusGreen: Color(hex: 0x3DD68C), statusBlue: Color(hex: 0x52A9FF), statusAmber: Color(hex: 0xF5B82E), statusRed: Color(hex: 0xF56565),
        timeoutText: Color(hex: 0xA88484),
        chartStroke: Color(hex: 0x8C8C8C),
        popoverSurface: Color(hex: 0x171717)
    )

    static let light = FlxCraftPalette(
        isDark: false,
        rail: Color(hex: 0xF3F3F5),
        listColumn: Color(hex: 0xF7F7F9),
        stage: Color(hex: 0xFAFAFB),
        stageNSColor: NSColor(srgbRed: 250 / 255, green: 250 / 255, blue: 251 / 255, alpha: 1),
        cardSurface: Color(hex: 0xFFFFFF),
        cardSecondary: Color(hex: 0xF7F7F9),
        cardBorder: Color.black.opacity(0.105),
        borderStrong: Color.black.opacity(0.185),
        hairline: Color.black.opacity(0.105),
        rowSelectedFill: Color(hex: 0xEEEEF1),
        rowHoverFill: Color.black.opacity(0.042),
        inputFill: Color.black.opacity(0.038),
        chipInactiveFill: Color(hex: 0xF0F0F3),
        chipActiveFill: Color(hex: 0x141416),
        chipActiveText: Color(hex: 0xFFFFFF),
        sidebarSelectedFill: Color.black.opacity(0.068),
        sidebarSelectedText: Color(hex: 0x141416),
        tileSelectedFill: Color(hex: 0xF0F0F3),
        tileSelectedBorder: Color.black.opacity(0.185),
        badgeFill: Color(hex: 0xEEEEF1), badgeBorder: Color.black.opacity(0.105),
        trackFill: Color.black.opacity(0.048),
        trackBorder: Color.black.opacity(0.075),
        thumbFill: Color(hex: 0xFFFFFF),
        btnBg: Color(hex: 0xFFFFFF),
        btnHover: Color(hex: 0xF5F5F7),
        btnBorder: Color.black.opacity(0.155),
        textPrimary: Color(hex: 0x141416),
        textSecondary: Color(hex: 0x52525B),
        textTertiary: Color(hex: 0x7E7E88),
        neutralMeta: Color(hex: 0x7E7E88),
        accent: Color(hex: 0x141416),
        accentHover: Color(hex: 0x2A2A2E),
        textOnAccent: Color(hex: 0xFFFFFF),
        statusGreen: Color(hex: 0x157A4B), statusBlue: Color(hex: 0x0066D6), statusAmber: Color(hex: 0xA85400), statusRed: Color(hex: 0xC92A2A),
        timeoutText: Color(hex: 0x8F6D6D),
        chartStroke: Color(hex: 0x52525B),
        popoverSurface: Color(hex: 0xFAFAFB)
    )

    static func resolve(_ theme: SolidTheme) -> FlxCraftPalette {
        theme == .dark ? .dark : .light
    }
}

@inline(__always) func _fs(_ sz2: Int, _ w: Int, _ c: Int, _ fl: Int = 0) -> Int { (fl << 17) | (sz2 << 10) | (w << 6) | c }

extension Color {
    init(hex: UInt32, alpha: Double = 1.0) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: alpha)
    }
}

@inline(never)
internal func _flxLtrTechnical(_ content: AnyView) -> AnyView {
    AnyView(content.environment(\.layoutDirection, .leftToRight))
}

@inline(never)
internal func _flxElevatedCard(
    _ content: AnyView,
    palette: FlxCraftPalette,
    cornerRadius: CGFloat
) -> AnyView {
    AnyView(_FlxPixelBoxSurfaceView(content: content, fill: palette.cardSurface, border: palette.cardBorder, radius: cornerRadius, requestedLineWidth: 0.5, ambientShadow: !palette.isDark))
}

@inline(never)
internal func _flxBoxSurface(
    _ content: AnyView,
    fill: Color,
    border: Color,
    radius: CGFloat,
    lineWidth: CGFloat
) -> AnyView {
    AnyView(_FlxPixelBoxSurfaceView(content: content, fill: fill, border: border, radius: radius, requestedLineWidth: lineWidth))
}

@inline(never)
internal func _flxCapsuleSurface(
    _ content: AnyView,
    fill: Color,
    border: Color,
    lineWidth: CGFloat
) -> AnyView {
    AnyView(_FlxPixelCapsuleSurfaceView(content: content, fill: fill, border: border, requestedLineWidth: lineWidth))
}

@inline(never)
internal func _flxBg(_ content: AnyView, fill: Color, radius: CGFloat) -> AnyView {
    AnyView(content.background(fill, in: flxRR(radius)))
}

@inline(never)
internal func _flxCapsuleBg(_ content: AnyView, fill: Color) -> AnyView {
    AnyView(content.background(fill, in: Capsule()))
}

@inline(never)
internal func _flxBox05(_ content: AnyView, fill: Color, border: Color, radius: CGFloat) -> AnyView {
    _flxBoxSurface(content, fill: fill, border: border, radius: radius, lineWidth: 0.5)
}

@inline(never)
internal func _flxCard12(_ content: AnyView, palette: FlxCraftPalette) -> AnyView {
    _flxElevatedCard(content, palette: palette, cornerRadius: 12)
}

extension AnyView {
    @inline(__always) func ltrTechnicalField() -> AnyView { _flxLtrTechnical(self) }
    @inline(__always) func craftElevatedCard(palette: FlxCraftPalette) -> AnyView { _flxCard12(self, palette: palette) }
    @inline(__always) func craftElevatedCard(palette: FlxCraftPalette, cornerRadius: CGFloat) -> AnyView {
        _flxElevatedCard(self, palette: palette, cornerRadius: cornerRadius)
    }
    @inline(__always) func craftBoxSurface(fill: Color, border: Color, radius: CGFloat = 8) -> AnyView {
        _flxBox05(self, fill: fill, border: border, radius: radius)
    }
    @inline(__always) func craftBoxSurface(fill: Color, border: Color, radius: CGFloat = 8, lineWidth: CGFloat) -> AnyView {
        _flxBoxSurface(self, fill: fill, border: border, radius: radius, lineWidth: lineWidth)
    }
    @inline(__always) func craftCapsuleSurface(fill: Color, border: Color, lineWidth: CGFloat = 0.5) -> AnyView {
        _flxCapsuleSurface(self, fill: fill, border: border, lineWidth: lineWidth)
    }
    @inline(__always) func craftBg(_ fill: Color, radius: CGFloat) -> AnyView { _flxBg(self, fill: fill, radius: radius) }
    @inline(__always) func craftCapsuleBg(_ fill: Color) -> AnyView { _flxCapsuleBg(self, fill: fill) }
    @inline(__always) func flxBox(_ p: FlxCraftPalette, _ f: Int, _ b: Int, _ r: CGFloat) -> AnyView { p.box(self, f, b, r) }
    @inline(__always) func flxBg(_ p: FlxCraftPalette, _ f: Int, _ r: CGFloat) -> AnyView { p.bg(self, f, r) }
    @inline(__always) func flxCard(_ p: FlxCraftPalette, _ h: CGFloat = 0, _ v: CGFloat = 0) -> AnyView { p.card(self, h, v) }
    @inline(__always) func flxPill(_ p: FlxCraftPalette, _ h: CGFloat, _ px: CGFloat, _ f: Int, _ b: Int, _ r: CGFloat) -> AnyView { p.pill(self, h, px, f, b, r) }
}

extension View {
    func ltrTechnicalField() -> AnyView { _flxLtrTechnical(AnyView(self)) }
    func craftElevatedCard(palette: FlxCraftPalette, cornerRadius: CGFloat = 12) -> AnyView { _flxElevatedCard(AnyView(self), palette: palette, cornerRadius: cornerRadius) }
    func craftBoxSurface(fill: Color, border: Color, radius: CGFloat = 8, lineWidth: CGFloat = 0.5) -> AnyView { _flxBoxSurface(AnyView(self), fill: fill, border: border, radius: radius, lineWidth: lineWidth) }
    func craftCapsuleSurface(fill: Color, border: Color, lineWidth: CGFloat = 0.5) -> AnyView { _flxCapsuleSurface(AnyView(self), fill: fill, border: border, lineWidth: lineWidth) }
    func craftBg(_ fill: Color, radius: CGFloat) -> AnyView { _flxBg(AnyView(self), fill: fill, radius: radius) }
    func craftCapsuleBg(_ fill: Color) -> AnyView { _flxCapsuleBg(AnyView(self), fill: fill) }
    func flxBox(_ p: FlxCraftPalette, _ f: Int, _ b: Int, _ r: CGFloat) -> AnyView { p.box(AnyView(self), f, b, r) }
    func flxBg(_ p: FlxCraftPalette, _ f: Int, _ r: CGFloat) -> AnyView { p.bg(AnyView(self), f, r) }
}

func craftConnectionDotColor(
    phase: DaemonConnectionPhase,
    isSysProxyEnabled: Bool,
    palette: FlxCraftPalette
) -> Color {
    switch phase {
    case .connected:
        return isSysProxyEnabled ? palette.statusGreen : palette.textTertiary
    case .connecting, .reconnecting:
        return palette.statusAmber
    case .offline:
        return palette.statusRed
    }
}

/// Muted 3-tier latency semantics (`> 0 && < 80 ms` emerald, `< 220 ms` amber, `>= 220 ms` red;
/// `timeout` uses restrained low-saturation warm gray-rose; `untested` or `<= 0` strictly neutral gray).
func craftLatencyColor(for display: NodeLatencyDisplay, palette: FlxCraftPalette) -> Color {
    switch display {
    case .measured(let ms):
        guard ms > 0 else { return palette.textTertiary }
        if ms < 80 {
            return palette.statusGreen
        } else if ms < 220 {
            return palette.statusAmber
        } else {
            return palette.statusRed
        }
    case .timeout:
        return palette.timeoutText
    case .untested:
        return palette.textTertiary
    }
}

@MainActor
func latencyText(for display: NodeLatencyDisplay, localeStore: GlobalLocaleStore) -> String {
    switch display {
    case .measured(let ms):
        return ms > 0 ? "\(ms) ms" : "—"
    case .timeout:
        return localeStore.ui(_Uk.nodes_timeout)
    case .untested:
        return "—"
    }
}
