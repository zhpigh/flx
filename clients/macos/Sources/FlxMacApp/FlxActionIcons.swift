// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Exact 24×24 SVG toolbar, row-action, and device vector icons matching `svgActIcon()`
/// and `deviceTypeIconSvg()` in `flx-design.html`. Reuses `_FlxSvgCanvasView` (zero duplicate View metadata).
enum FlxActionIconKind {
    case speed, setExit, plus, refresh, probe, fallbackPin, qrScan, ellipsis, copy, cmdKey
    case chevRight, chevDown, check, edit, restore
    case devLaptop, devPhone, devTablet, devDesktop

    static func forDeviceSymbol(_ symbol: String) -> FlxActionIconKind {
        let low = symbol.lowercased()
        if low.contains("iphone") || low.contains("phone") { return .devPhone }
        if low.contains("ipad") || low.contains("tablet") { return .devTablet }
        if low.contains("desktop") || low.contains("display") || low.contains("server") || low.contains("macmini") { return .devDesktop }
        return .devLaptop
    }
}

@inline(never)
func flxActionIcon(_ kind: FlxActionIconKind, size: CGFloat = 14, color: Color) -> AnyView {
    AnyView(_FlxSvgCanvasView(size: size, color: color) { ctx, col in
        FlxActionIconDraw.draw(kind, in: &ctx, color: col)
    })
}

private enum FlxActionIconDraw {
    static func draw(_ kind: FlxActionIconKind, in ctx: inout GraphicsContext, color: Color) {
        switch kind {
        case .speed: drawSpeed(&ctx, color)
        case .setExit: drawSetExit(&ctx, color)
        case .plus: drawPlus(&ctx, color)
        case .refresh: drawRefresh(&ctx, color)
        case .probe: drawProbe(&ctx, color)
        case .fallbackPin: drawFallbackPin(&ctx, color)
        case .qrScan: drawQrScan(&ctx, color)
        case .ellipsis: drawEllipsis(&ctx, color)
        case .copy: drawCopy(&ctx, color)
        case .cmdKey: drawCmdKey(&ctx, color)
        case .chevRight: drawChevRight(&ctx, color)
        case .chevDown: drawChevDown(&ctx, color)
        case .check: drawCheck(&ctx, color)
        case .edit: drawEdit(&ctx, color)
        case .restore: drawRestore(&ctx, color)
        case .devLaptop: drawDevLaptop(&ctx, color)
        case .devPhone: drawDevPhone(&ctx, color)
        case .devTablet: drawDevTablet(&ctx, color)
        case .devDesktop: drawDevDesktop(&ctx, color)
        }
    }

    private static func st(_ w: CGFloat) -> StrokeStyle {
        StrokeStyle(lineWidth: w, lineCap: .round, lineJoin: .round)
    }

    @inline(__always) private static func drawSpeed(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 13, y: 3)); p.addLine(to: CGPoint(x: 4, y: 13.5)); p.addLine(to: CGPoint(x: 11.8, y: 13.5))
        p.addLine(to: CGPoint(x: 11, y: 21)); p.addLine(to: CGPoint(x: 20, y: 10.5)); p.addLine(to: CGPoint(x: 12.2, y: 10.5))
        p.closeSubpath()
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawSetExit(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 3, y: 11.2)); p.addLine(to: CGPoint(x: 21, y: 3))
        p.addLine(to: CGPoint(x: 12.8, y: 21)); p.addLine(to: CGPoint(x: 10.6, y: 13.4)); p.closeSubpath()
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawPlus(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 12, y: 5)); p.addLine(to: CGPoint(x: 12, y: 19))
        p.move(to: CGPoint(x: 5, y: 12)); p.addLine(to: CGPoint(x: 19, y: 12))
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawRefresh(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addArc(center: CGPoint(x: 12, y: 12), radius: 8.2, startAngle: .degrees(0), endAngle: .degrees(315), clockwise: false)
        p.move(to: CGPoint(x: 20.2, y: 3.8)); p.addLine(to: CGPoint(x: 20.2, y: 9.2)); p.addLine(to: CGPoint(x: 14.8, y: 9.2))
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawProbe(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addEllipse(in: CGRect(x: 2.5, y: 2.5, width: 16, height: 16))
        p.move(to: CGPoint(x: 21, y: 21)); p.addLine(to: CGPoint(x: 16.4, y: 16.4))
        p.move(to: CGPoint(x: 7.5, y: 10.5)); p.addLine(to: CGPoint(x: 9.8, y: 12.8)); p.addLine(to: CGPoint(x: 13.8, y: 8.5))
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawFallbackPin(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 12, y: 4)); p.addLine(to: CGPoint(x: 12, y: 15))
        p.move(to: CGPoint(x: 7.5, y: 10.5)); p.addLine(to: CGPoint(x: 12, y: 15)); p.addLine(to: CGPoint(x: 16.5, y: 10.5))
        p.move(to: CGPoint(x: 5, y: 20)); p.addLine(to: CGPoint(x: 19, y: 20))
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawQrScan(_ ctx: inout GraphicsContext, _ color: Color) {
        let k: CGFloat = 2.0 * 0.55228475
        var p = Path()
        p.move(to: CGPoint(x: 4, y: 8)); p.addLine(to: CGPoint(x: 4, y: 6))
        p.addCurve(to: CGPoint(x: 6, y: 4), control1: CGPoint(x: 4, y: 6 - k), control2: CGPoint(x: 6 - k, y: 4))
        p.addLine(to: CGPoint(x: 8, y: 4))
        p.move(to: CGPoint(x: 16, y: 4)); p.addLine(to: CGPoint(x: 18, y: 4))
        p.addCurve(to: CGPoint(x: 20, y: 6), control1: CGPoint(x: 18 + k, y: 4), control2: CGPoint(x: 20, y: 6 - k))
        p.addLine(to: CGPoint(x: 20, y: 8))
        p.move(to: CGPoint(x: 20, y: 16)); p.addLine(to: CGPoint(x: 20, y: 18))
        p.addCurve(to: CGPoint(x: 18, y: 20), control1: CGPoint(x: 20, y: 18 + k), control2: CGPoint(x: 18 + k, y: 20))
        p.addLine(to: CGPoint(x: 16, y: 20))
        p.move(to: CGPoint(x: 8, y: 20)); p.addLine(to: CGPoint(x: 6, y: 20))
        p.addCurve(to: CGPoint(x: 4, y: 18), control1: CGPoint(x: 6 - k, y: 20), control2: CGPoint(x: 4, y: 18 + k))
        p.addLine(to: CGPoint(x: 4, y: 16))
        p.addRoundedRect(in: CGRect(x: 8, y: 8, width: 3, height: 3), cornerSize: CGSize(width: 0.5, height: 0.5))
        p.addRoundedRect(in: CGRect(x: 13, y: 8, width: 3, height: 3), cornerSize: CGSize(width: 0.5, height: 0.5))
        p.addRoundedRect(in: CGRect(x: 8, y: 13, width: 3, height: 3), cornerSize: CGSize(width: 0.5, height: 0.5))
        p.move(to: CGPoint(x: 13, y: 13)); p.addLine(to: CGPoint(x: 16, y: 13)); p.addLine(to: CGPoint(x: 16, y: 16))
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawEllipsis(_ ctx: inout GraphicsContext, _ color: Color) {
        for cx in [5.0, 12.0, 19.0] {
            ctx.fill(Path(ellipseIn: CGRect(x: cx - 1.5, y: 10.5, width: 3, height: 3)), with: .color(color))
        }
    }

    @inline(__always) private static func drawCopy(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 10, y: 9, width: 11, height: 11), cornerSize: CGSize(width: 2, height: 2))
        let k: CGFloat = 2.0 * 0.55228475
        p.move(to: CGPoint(x: 6, y: 15)); p.addLine(to: CGPoint(x: 5, y: 15))
        p.addCurve(to: CGPoint(x: 3, y: 13), control1: CGPoint(x: 5 - k, y: 15), control2: CGPoint(x: 3, y: 13 + k))
        p.addLine(to: CGPoint(x: 3, y: 5))
        p.addCurve(to: CGPoint(x: 5, y: 3), control1: CGPoint(x: 3, y: 5 - k), control2: CGPoint(x: 5 - k, y: 3))
        p.addLine(to: CGPoint(x: 13, y: 3))
        p.addCurve(to: CGPoint(x: 15, y: 5), control1: CGPoint(x: 13 + k, y: 3), control2: CGPoint(x: 15, y: 5 - k))
        p.addLine(to: CGPoint(x: 15, y: 6))
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawCmdKey(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 9, y: 9, width: 6, height: 6), cornerSize: CGSize(width: 0.5, height: 0.5))
        p.addArc(center: CGPoint(x: 6, y: 6), radius: 3, startAngle: .degrees(90), endAngle: .degrees(0), clockwise: false)
        p.addArc(center: CGPoint(x: 18, y: 6), radius: 3, startAngle: .degrees(180), endAngle: .degrees(90), clockwise: false)
        p.addArc(center: CGPoint(x: 18, y: 18), radius: 3, startAngle: .degrees(270), endAngle: .degrees(180), clockwise: false)
        p.addArc(center: CGPoint(x: 6, y: 18), radius: 3, startAngle: .degrees(0), endAngle: .degrees(270), clockwise: false)
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawChevRight(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 9, y: 6)); p.addLine(to: CGPoint(x: 15, y: 12)); p.addLine(to: CGPoint(x: 9, y: 18))
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawChevDown(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 6, y: 9)); p.addLine(to: CGPoint(x: 12, y: 15)); p.addLine(to: CGPoint(x: 18, y: 9))
        ctx.stroke(p, with: .color(color), style: st(1.30))
    }

    @inline(__always) private static func drawCheck(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 5, y: 12.5)); p.addLine(to: CGPoint(x: 10, y: 17.5)); p.addLine(to: CGPoint(x: 19, y: 7))
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawEdit(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 12, y: 20)); p.addLine(to: CGPoint(x: 21, y: 20))
        p.move(to: CGPoint(x: 16.5, y: 3.5)); p.addLine(to: CGPoint(x: 19.5, y: 6.5))
        p.addLine(to: CGPoint(x: 7, y: 19)); p.addLine(to: CGPoint(x: 3, y: 20)); p.addLine(to: CGPoint(x: 4, y: 16))
        p.closeSubpath()
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawRestore(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addArc(center: CGPoint(x: 12, y: 12), radius: 8.2, startAngle: .degrees(180), endAngle: .degrees(225), clockwise: true)
        p.move(to: CGPoint(x: 3, y: 3)); p.addLine(to: CGPoint(x: 3, y: 8)); p.addLine(to: CGPoint(x: 8, y: 8))
        ctx.stroke(p, with: .color(color), style: st(1.35))
    }

    @inline(__always) private static func drawDevLaptop(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 3.5, y: 4.5, width: 17, height: 11.5), cornerSize: CGSize(width: 2, height: 2))
        p.move(to: CGPoint(x: 2, y: 18.5)); p.addLine(to: CGPoint(x: 22, y: 18.5))
        ctx.stroke(p, with: .color(color), style: st(1.25))
    }

    @inline(__always) private static func drawDevPhone(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 6, y: 2.5, width: 12, height: 19), cornerSize: CGSize(width: 2.5, height: 2.5))
        p.move(to: CGPoint(x: 10.5, y: 18.2)); p.addLine(to: CGPoint(x: 13.5, y: 18.2))
        ctx.stroke(p, with: .color(color), style: st(1.25))
    }

    @inline(__always) private static func drawDevTablet(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 4, y: 3, width: 16, height: 18), cornerSize: CGSize(width: 2.2, height: 2.2))
        p.move(to: CGPoint(x: 10.5, y: 18)); p.addLine(to: CGPoint(x: 13.5, y: 18))
        ctx.stroke(p, with: .color(color), style: st(1.25))
    }

    @inline(__always) private static func drawDevDesktop(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 3, y: 4, width: 18, height: 12), cornerSize: CGSize(width: 2, height: 2))
        p.move(to: CGPoint(x: 8, y: 20)); p.addLine(to: CGPoint(x: 16, y: 20))
        p.move(to: CGPoint(x: 12, y: 16)); p.addLine(to: CGPoint(x: 12, y: 20))
        ctx.stroke(p, with: .color(color), style: st(1.25))
    }
}

/// Exact 24×24 theme mode vector icons matching `themeModeIconSvg()` in `flx-design.html`:
/// monitor (`系统`), 8-ray sun (`浅色`), and crescent moon (`深色`).
@inline(never)
func flxThemeModeIcon(
    _ pref: ThemePreference,
    size: CGFloat = 13.5,
    strokeWidth: CGFloat = 1.30,
    color: Color
) -> AnyView {
    AnyView(_FlxSvgCanvasView(size: size, color: color) { ctx, col in
        let style = StrokeStyle(lineWidth: strokeWidth, lineCap: .round, lineJoin: .round)
        var p = Path()
        switch pref {
        case .system:
            p.addRoundedRect(in: CGRect(x: 3, y: 4.5, width: 18, height: 12), cornerSize: CGSize(width: 2, height: 2))
            p.move(to: CGPoint(x: 8.5, y: 20)); p.addLine(to: CGPoint(x: 15.5, y: 20))
            p.move(to: CGPoint(x: 12, y: 16.5)); p.addLine(to: CGPoint(x: 12, y: 20))
        case .light:
            p.addEllipse(in: CGRect(x: 8, y: 8, width: 8, height: 8))
            let rays: [(CGFloat, CGFloat, CGFloat, CGFloat)] = [
                (12, 2.5, 12, 4.5), (12, 19.5, 12, 21.5),
                (4.93, 4.93, 6.34, 6.34), (17.66, 17.66, 19.07, 19.07),
                (2.5, 12, 4.5, 12), (19.5, 12, 21.5, 12),
                (4.93, 19.07, 6.34, 17.66), (17.66, 6.34, 19.07, 4.93),
            ]
            for (x1, y1, x2, y2) in rays {
                p.move(to: CGPoint(x: x1, y: y1)); p.addLine(to: CGPoint(x: x2, y: y2))
            }
        case .dark:
            p.addArc(
                center: CGPoint(x: 12.6145, y: 11.3855),
                radius: 8.2,
                startAngle: .degrees(22.32),
                endAngle: .degrees(-112.32),
                clockwise: false
            )
            p.addArc(
                center: CGPoint(x: 14.85, y: 9.15),
                radius: 7.5660,
                startAngle: .degrees(-135),
                endAngle: .degrees(45),
                clockwise: true
            )
            p.closeSubpath()
        }
        ctx.stroke(p, with: .color(col), style: style)
    })
}
