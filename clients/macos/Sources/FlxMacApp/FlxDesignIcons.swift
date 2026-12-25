// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Exact 24×24 SVG vector icons matching `flx-design.html` (`navIcon`, `sidebarToggleSvg`,
/// and `settingsTabIcon`) rendered cleanly at 1× and 2× Retina via SwiftUI `Canvas`.
enum FlxDesignIconKind {
    // Main sidebar (`19×19`, stroke `1.3` round cap/join)
    case sidebarToggle, navHome, navProxy, navMesh, navFeedback, navSettings
    // Settings sidebar (`16×16`, stroke `1.45` round cap/join)
    case settingsGeneral, settingsCliMcp, settingsPermissions, settingsLogs, settingsAdvanced, settingsAbout, settingsAi, settingsRules

    static func forSettingsSection(_ section: SettingsSection) -> FlxDesignIconKind {
        switch section {
        case .general: return .settingsGeneral
        case .openAccess: return .settingsCliMcp
        case .permissions: return .settingsPermissions
        case .activityLog: return .settingsLogs
        case .advanced: return .settingsAdvanced
        case .about: return .settingsAbout
        case .aiModels: return .settingsAi
        case .proxyRouting: return .settingsRules
        case .mesh: return .navMesh
        case .feedback: return .navFeedback
        }
    }
}

/// Shared single-specialization SwiftUI `Canvas` host for all 24×24 exact `flx-design.html` SVG icons.
struct _FlxSvgCanvasView: View {
    let size: CGFloat
    let color: Color
    let draw: (inout GraphicsContext, Color) -> Void

    var body: some View {
        Canvas { ctx, sz in
            let s = min(sz.width, sz.height) / 24.0
            ctx.scaleBy(x: s, y: s)
            draw(&ctx, color)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

@inline(never)
func flxDesignIcon(_ kind: FlxDesignIconKind, size: CGFloat, color: Color) -> AnyView {
    AnyView(_FlxSvgCanvasView(size: size, color: color) { ctx, col in
        FlxDesignIconDraw.draw(kind, in: &ctx, color: col)
    })
}

private enum FlxDesignIconDraw {
    static func draw(_ kind: FlxDesignIconKind, in ctx: inout GraphicsContext, color: Color) {
        switch kind {
        case .sidebarToggle: drawSidebarToggle(&ctx, color)
        case .navHome: drawNavHome(&ctx, color)
        case .navProxy: drawNavProxy(&ctx, color)
        case .navMesh: drawNavMesh(&ctx, color)
        case .navFeedback: drawNavFeedback(&ctx, color)
        case .navSettings: drawNavSettings(&ctx, color)
        case .settingsGeneral: drawSettingsGeneral(&ctx, color)
        case .settingsCliMcp: drawSettingsCliMcp(&ctx, color)
        case .settingsPermissions: drawSettingsPermissions(&ctx, color)
        case .settingsLogs: drawSettingsLogs(&ctx, color)
        case .settingsAdvanced: drawSettingsAdvanced(&ctx, color)
        case .settingsAbout: drawSettingsAbout(&ctx, color)
        #if !FLX_LEAN_RELEASE
        case .settingsAi: drawSettingsAi(&ctx, color)
        case .settingsRules: drawSettingsRules(&ctx, color)
        #else
        case .settingsAi, .settingsRules: drawSettingsGeneral(&ctx, color)
        #endif
        }
    }

    private static func strokeStyle(_ width: CGFloat) -> StrokeStyle {
        StrokeStyle(lineWidth: width, lineCap: .round, lineJoin: .round)
    }

    // MARK: - Main Sidebar (`navIcon`, `sidebarToggleSvg`, 19×19, stroke-width 1.3)

    @inline(__always) private static func drawSidebarToggle(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addRoundedRect(in: CGRect(x: 3.5, y: 4.5, width: 17, height: 15), cornerSize: CGSize(width: 2.5, height: 2.5))
        p.move(to: CGPoint(x: 9.5, y: 4.5)); p.addLine(to: CGPoint(x: 9.5, y: 19.5))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.25))
    }

    @inline(__always) private static func drawNavHome(_ ctx: inout GraphicsContext, _ color: Color) {
        let k: CGFloat = 0.55228475
        var p = Path()
        p.move(to: CGPoint(x: 4, y: 10.8)); p.addLine(to: CGPoint(x: 12, y: 4.2)); p.addLine(to: CGPoint(x: 20, y: 10.8))
        let c1: CGFloat = 1.4 * k
        p.move(to: CGPoint(x: 6, y: 9.4)); p.addLine(to: CGPoint(x: 6, y: 18.8))
        p.addCurve(to: CGPoint(x: 7.4, y: 20.2), control1: CGPoint(x: 6, y: 18.8 + c1), control2: CGPoint(x: 7.4 - c1, y: 20.2))
        p.addLine(to: CGPoint(x: 16.6, y: 20.2))
        p.addCurve(to: CGPoint(x: 18, y: 18.8), control1: CGPoint(x: 16.6 + c1, y: 20.2), control2: CGPoint(x: 18, y: 18.8 + c1))
        p.addLine(to: CGPoint(x: 18, y: 9.4))
        let c2: CGFloat = 1.2 * k
        p.move(to: CGPoint(x: 10, y: 20.2)); p.addLine(to: CGPoint(x: 10, y: 15.4))
        p.addCurve(to: CGPoint(x: 11.2, y: 14.2), control1: CGPoint(x: 10, y: 15.4 - c2), control2: CGPoint(x: 11.2 - c2, y: 14.2))
        p.addLine(to: CGPoint(x: 12.8, y: 14.2))
        p.addCurve(to: CGPoint(x: 14, y: 15.4), control1: CGPoint(x: 12.8 + c2, y: 14.2), control2: CGPoint(x: 14, y: 15.4 - c2))
        p.addLine(to: CGPoint(x: 14, y: 20.2))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.25))
    }

    @inline(__always) private static func drawNavProxy(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addEllipse(in: CGRect(x: 4, y: 4, width: 16, height: 16))
        p.move(to: CGPoint(x: 4.2, y: 12)); p.addLine(to: CGPoint(x: 19.8, y: 12))
        p.move(to: CGPoint(x: 12, y: 4))
        p.addCurve(to: CGPoint(x: 15.5, y: 12), control1: CGPoint(x: 14.3, y: 6.3), control2: CGPoint(x: 15.5, y: 9))
        p.addCurve(to: CGPoint(x: 12, y: 20), control1: CGPoint(x: 15.5, y: 15), control2: CGPoint(x: 14.3, y: 17.7))
        p.addCurve(to: CGPoint(x: 8.5, y: 12), control1: CGPoint(x: 9.7, y: 17.7), control2: CGPoint(x: 8.5, y: 15))
        p.addCurve(to: CGPoint(x: 12, y: 4), control1: CGPoint(x: 8.5, y: 9), control2: CGPoint(x: 9.7, y: 6.3))
        p.closeSubpath()
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.25))
    }

    @inline(__always) private static func drawNavMesh(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addEllipse(in: CGRect(x: 9.7, y: 3.7, width: 4.6, height: 4.6))
        p.addEllipse(in: CGRect(x: 3.7, y: 14.9, width: 4.6, height: 4.6))
        p.addEllipse(in: CGRect(x: 15.7, y: 14.9, width: 4.6, height: 4.6))
        p.move(to: CGPoint(x: 10.8, y: 8.1)); p.addLine(to: CGPoint(x: 7.2, y: 15.1))
        p.move(to: CGPoint(x: 13.2, y: 8.1)); p.addLine(to: CGPoint(x: 16.8, y: 15.1))
        p.move(to: CGPoint(x: 8.4, y: 17.2)); p.addLine(to: CGPoint(x: 15.6, y: 17.2))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.25))
    }

    @inline(__always) private static func drawNavFeedback(_ ctx: inout GraphicsContext, _ color: Color) {
        let c: CGFloat = 2.0 * 0.55228475
        var p = Path()
        p.move(to: CGPoint(x: 5, y: 6.5))
        p.addCurve(to: CGPoint(x: 7, y: 4.5), control1: CGPoint(x: 5, y: 6.5 - c), control2: CGPoint(x: 7 - c, y: 4.5))
        p.addLine(to: CGPoint(x: 17, y: 4.5))
        p.addCurve(to: CGPoint(x: 19, y: 6.5), control1: CGPoint(x: 17 + c, y: 4.5), control2: CGPoint(x: 19, y: 6.5 - c))
        p.addLine(to: CGPoint(x: 19, y: 14.0))
        p.addCurve(to: CGPoint(x: 17, y: 16.0), control1: CGPoint(x: 19, y: 14.0 + c), control2: CGPoint(x: 17 + c, y: 16.0))
        p.addLine(to: CGPoint(x: 9.8, y: 16.0)); p.addLine(to: CGPoint(x: 6.0, y: 19.5))
        p.addLine(to: CGPoint(x: 6.0, y: 16.0)); p.addLine(to: CGPoint(x: 7.0, y: 16.0))
        p.addCurve(to: CGPoint(x: 5, y: 14.0), control1: CGPoint(x: 7 - c, y: 16.0), control2: CGPoint(x: 5, y: 14.0 + c))
        p.closeSubpath()
        p.move(to: CGPoint(x: 8.8, y: 9.2)); p.addLine(to: CGPoint(x: 15.2, y: 9.2))
        p.move(to: CGPoint(x: 8.8, y: 12.4)); p.addLine(to: CGPoint(x: 12.8, y: 12.4))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.25))
    }

    @inline(__always) private static func drawNavSettings(_ ctx: inout GraphicsContext, _ color: Color) {
        ctx.translateBy(x: 12, y: 12); ctx.scaleBy(x: 0.80, y: 0.80)
        var p = Path()
        p.addEllipse(in: CGRect(x: -3.2, y: -3.2, width: 6.4, height: 6.4))
        for i in 0..<8 {
            let a = CGFloat(i) * (.pi / 4.0)
            let ca = cos(a), sa = sin(a)
            func rot(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x * ca - y * sa, y: x * sa + y * ca) }
            if i == 0 { p.move(to: rot(-2.0, -9.0)) }
            p.addCurve(to: rot(0, -11.0), control1: rot(-2.0, -10.1), control2: rot(-1.1, -11.0))
            p.addCurve(to: rot(2.0, -9.0), control1: rot(1.1, -11.0), control2: rot(2.0, -10.1))
            p.addCurve(to: rot(3.0, -7.4), control1: rot(2.0, -8.1), control2: rot(2.4, -7.65))
            p.addCurve(to: rot(4.95, -7.78), control1: rot(3.75, -7.1), control2: rot(4.4, -7.2))
        }
        p.closeSubpath()
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.56))
    }

    // MARK: - Settings Sidebar (`settingsTabIcon`, 16×16, stroke-width 1.45)

    @inline(__always) private static func drawSettingsGeneral(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 4, y: 7)); p.addLine(to: CGPoint(x: 7, y: 7))
        p.move(to: CGPoint(x: 11, y: 7)); p.addLine(to: CGPoint(x: 20, y: 7))
        p.addEllipse(in: CGRect(x: 7, y: 5, width: 4, height: 4))
        p.move(to: CGPoint(x: 4, y: 17)); p.addLine(to: CGPoint(x: 13, y: 17))
        p.move(to: CGPoint(x: 17, y: 17)); p.addLine(to: CGPoint(x: 20, y: 17))
        p.addEllipse(in: CGRect(x: 13, y: 15, width: 4, height: 4))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }

    @inline(__always) private static func drawSettingsCliMcp(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 4, y: 17)); p.addLine(to: CGPoint(x: 10, y: 11)); p.addLine(to: CGPoint(x: 4, y: 5))
        p.move(to: CGPoint(x: 12, y: 19)); p.addLine(to: CGPoint(x: 20, y: 19))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }

    @inline(__always) private static func drawSettingsPermissions(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 12, y: 3)); p.addLine(to: CGPoint(x: 19, y: 6)); p.addLine(to: CGPoint(x: 19, y: 11.5))
        p.addCurve(to: CGPoint(x: 12, y: 21), control1: CGPoint(x: 19, y: 16), control2: CGPoint(x: 16, y: 19.3))
        p.addCurve(to: CGPoint(x: 5, y: 11.5), control1: CGPoint(x: 8, y: 19.3), control2: CGPoint(x: 5, y: 16))
        p.addLine(to: CGPoint(x: 5, y: 6)); p.closeSubpath()
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }

    @inline(__always) private static func drawSettingsLogs(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 4, y: 6)); p.addLine(to: CGPoint(x: 20, y: 6))
        p.move(to: CGPoint(x: 4, y: 12)); p.addLine(to: CGPoint(x: 20, y: 12))
        p.move(to: CGPoint(x: 4, y: 18)); p.addLine(to: CGPoint(x: 14, y: 18))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }

    @inline(__always) private static func drawSettingsAdvanced(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 16, y: 18)); p.addLine(to: CGPoint(x: 22, y: 12)); p.addLine(to: CGPoint(x: 16, y: 6))
        p.move(to: CGPoint(x: 8, y: 6)); p.addLine(to: CGPoint(x: 2, y: 12)); p.addLine(to: CGPoint(x: 8, y: 18))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }

    @inline(__always) private static func drawSettingsAbout(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addEllipse(in: CGRect(x: 3, y: 3, width: 18, height: 18))
        p.move(to: CGPoint(x: 12, y: 11)); p.addLine(to: CGPoint(x: 12, y: 16))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
        ctx.fill(Path(ellipseIn: CGRect(x: 10.85, y: 6.85, width: 2.3, height: 2.3)), with: .color(color))
    }

    #if !FLX_LEAN_RELEASE
    private static func drawSettingsAi(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.move(to: CGPoint(x: 11, y: 3.5)); p.addLine(to: CGPoint(x: 13.2, y: 9.7))
        p.addLine(to: CGPoint(x: 19.5, y: 12)); p.addLine(to: CGPoint(x: 13.2, y: 14.3))
        p.addLine(to: CGPoint(x: 11, y: 20.5)); p.addLine(to: CGPoint(x: 8.8, y: 14.3))
        p.addLine(to: CGPoint(x: 2.5, y: 12)); p.addLine(to: CGPoint(x: 8.8, y: 9.7)); p.closeSubpath()
        p.move(to: CGPoint(x: 19, y: 3)); p.addLine(to: CGPoint(x: 19, y: 7))
        p.move(to: CGPoint(x: 17, y: 5)); p.addLine(to: CGPoint(x: 21, y: 5))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }

    private static func drawSettingsRules(_ ctx: inout GraphicsContext, _ color: Color) {
        var p = Path()
        p.addEllipse(in: CGRect(x: 3.8, y: 3.8, width: 4.4, height: 4.4))
        p.addEllipse(in: CGRect(x: 15.8, y: 3.8, width: 4.4, height: 4.4))
        p.addEllipse(in: CGRect(x: 9.8, y: 15.8, width: 4.4, height: 4.4))
        let k: CGFloat = 0.55228475 * 3.0
        p.move(to: CGPoint(x: 6, y: 8.2)); p.addLine(to: CGPoint(x: 6, y: 10.5))
        p.addCurve(to: CGPoint(x: 9, y: 13.5), control1: CGPoint(x: 6, y: 10.5 + k), control2: CGPoint(x: 9 - k, y: 13.5))
        p.addLine(to: CGPoint(x: 15, y: 13.5))
        p.addCurve(to: CGPoint(x: 18, y: 10.5), control1: CGPoint(x: 15 + k, y: 13.5), control2: CGPoint(x: 18, y: 10.5 + k))
        p.addLine(to: CGPoint(x: 18, y: 8.2))
        p.move(to: CGPoint(x: 12, y: 13.5)); p.addLine(to: CGPoint(x: 12, y: 15.8))
        ctx.stroke(p, with: .color(color), style: strokeStyle(1.30))
    }
    #endif
}
