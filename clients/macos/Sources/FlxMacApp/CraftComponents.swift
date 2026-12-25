// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Thin facade over `FlxClientCore.FlxYoukunBrand` for macOS SwiftUI and menu bar rendering.
enum FlxYoukunMark {
    static var secondaryPath: CGPath { FlxYoukunBrand.secondaryPath }
    static var primaryPath: CGPath { FlxYoukunBrand.primaryPath }

    static func makeMenuBarTemplateImage(active: Bool = true, progress: Double = 0.0) -> NSImage {
        FlxYoukunBrand.makeMenuBarTemplateImage(active: active, progress: progress)
    }
}

/// Frameless pure-vector Youkun brand mark matching V1 `flx-design.html` (zero squircle tile box).
/// Renders directly on the surface in `#F5F5F5/#A6A6A6` (Dark) or `#111111/#666666` (Light).
@MainActor @inline(never)
func FlxBrandMark(size: CGFloat = 24, isDark: Bool = false) -> AnyView {
    let primaryColor = isDark ? Color(hex: 0xF5F5F5) : Color(hex: 0x141416)
    let secondaryColor = isDark ? Color(hex: 0xA6A6A6) : Color(hex: 0x7E7E88)
    return AnyView(
        Canvas { ctx, canvasSize in
            let s = min(canvasSize.width, canvasSize.height) / 512.0
            ctx.scaleBy(x: s, y: s)
            ctx.fill(Path(FlxYoukunMark.secondaryPath), with: .color(secondaryColor), style: FillStyle(eoFill: true))
            ctx.fill(Path(FlxYoukunMark.primaryPath), with: .color(primaryColor), style: FillStyle(eoFill: true))
        }
        .frame(width: size, height: size)
        .accessibilityLabel("flx")
    )
}

/// Crisp 6pt flat status indicator dot (zero glow halo, zero infinite animation).
@inline(never)
func CraftStatusDot(color: Color) -> AnyView { CraftStatusDot(color: color, size: 6) }

@inline(never)
func CraftStatusDot(color: Color, size: CGFloat) -> AnyView {
    AnyView(Circle().fill(color).frame(width: size, height: size))
}

/// Precision 3-bar signal strength icon (`< 80 ms` emerald, `< 220 ms` amber, `>= 220 ms` / timeout red).
@inline(never)
func SignalStrengthBars(display: NodeLatencyDisplay, palette: FlxCraftPalette, compact: Bool = false) -> AnyView {
    let activeBars: Int
    switch display {
    case .measured(let ms): activeBars = ms == 0 ? 0 : (ms < 80 ? 3 : (ms < 220 ? 2 : 1))
    case .timeout: activeBars = 1
    case .untested: activeBars = 0
    }
    let activeColor = craftLatencyColor(for: display, palette: palette)
    let inactiveColor = palette.isDark ? Color.white.opacity(0.14) : Color.black.opacity(0.12)
    let barW: CGFloat = compact ? 2.0 : 2.2
    let gap: CGFloat = compact ? 1.4 : 1.7
    let h0: CGFloat = 4
    let h1: CGFloat = compact ? 6.5 : 7
    let h2: CGFloat = compact ? 9 : 10
    return AnyView(HStack(alignment: .bottom, spacing: gap) {
        flxRR(barW / 2).fill(0 < activeBars ? activeColor : inactiveColor).frame(width: barW, height: h0)
        flxRR(barW / 2).fill(1 < activeBars ? activeColor : inactiveColor).frame(width: barW, height: h1)
        flxRR(barW / 2).fill(2 < activeBars ? activeColor : inactiveColor).frame(width: barW, height: h2)
    }
    .frame(height: h2, alignment: .bottom))
}

/// Monochrome low-saturation protocol micro-pill (`6 pt` radius, matching mgo's `USB` pill).
@inline(never)
func CraftProtocolBadge(label: String, palette: FlxCraftPalette) -> AnyView {
    flxText(label, 10.5, .medium, palette.textTertiary, .rounded)
        .flxPad(.horizontal, 7)
        .flxFrame(height: 20)
        .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
        .ltrTechnicalField()
}

/// Minimalist crisp `1.5 pt` neutral charcoal throughput curve with subtle translucent area wash.
@inline(never)
func SpeedSparklineView(
    samples: [Double],
    isActive: Bool,
    palette: FlxCraftPalette,
    showReferenceBaseline: Bool = true
) -> AnyView {
    guard TrafficFormatter.hasLiveSparklineSignal(samples: samples, isActive: isActive) else {
        return AnyView(Color.clear)
    }
    let vals = TrafficFormatter.normalizedSparklinePoints(samples: samples, isActive: isActive, minPoints: 8)
    return AnyView(GeometryReader { geo in
        let w = max(1, geo.size.width)
        let h = max(1, geo.size.height)
        let usableH = max(2, h - 8)
        let usableW = max(2, w - 2)
        let count = vals.count
        let pts: [CGPoint] = vals.enumerated().map { idx, norm in
            let x = count > 1 ? 1 + (CGFloat(idx) / CGFloat(count - 1)) * usableW : usableW / 2
            return CGPoint(x: x, y: 6 + (1.0 - CGFloat(norm)) * usableH)
        }
        let line = _sparklinePath(points: pts)
        let area = _sparklineAreaPath(line: line, points: pts, height: h)
        ZStack(alignment: .bottom) {
            if showReferenceBaseline {
                VStack { Spacer(); flxDivider(palette.hairline) }
            }
            area.fill(
                LinearGradient(
                    colors: [
                        palette.chartStroke.opacity(palette.isDark ? 0.20 : 0.12),
                        palette.chartStroke.opacity(palette.isDark ? 0.04 : 0.02),
                        .clear
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
            )
            line.stroke(
                palette.chartStroke,
                style: StrokeStyle(lineWidth: 1.35, lineCap: .round, lineJoin: .round)
            )
        }
    })
    .ltrTechnicalField()
}

@inline(never)
private func _sparklineAreaPath(line: Path, points: [CGPoint], height: CGFloat) -> Path {
    var area = line
    guard let first = points.first, let last = points.last else { return area }
    area.addLine(to: CGPoint(x: last.x, y: height))
    area.addLine(to: CGPoint(x: first.x, y: height))
    area.closeSubpath()
    return area
}

@inline(never)
private func _sparklinePath(points: [CGPoint]) -> Path {
    var path = Path()
    guard let first = points.first else { return path }
    path.move(to: first)
    guard points.count > 1 else { return path }
    for i in 1..<points.count {
        let prev = points[i - 1], curr = points[i], midX = (prev.x + curr.x) * 0.5
        path.addCurve(to: curr, control1: CGPoint(x: midX, y: prev.y), control2: CGPoint(x: midX, y: curr.y))
    }
    return path
}

/// Compact shared SwiftUI primitive builders (avoids repeated generic `ModifiedContent` / default-arg thunks).
@inline(never)
func flxFont(
    _ size: CGFloat,
    _ weight: Font.Weight = .regular,
    _ design: Font.Design = .default
) -> Font {
    .system(size: size, weight: weight, design: design)
}

@inline(never)
func flxRR(_ radius: CGFloat) -> RoundedRectangle {
    RoundedRectangle(cornerRadius: radius, style: .continuous)
}

@inline(never)
func flxText(_ text: String, _ size: CGFloat, _ weight: Font.Weight, _ color: Color) -> AnyView {
    AnyView(Text(text).font(.system(size: size, weight: weight, design: .default)).foregroundColor(color))
}

@inline(never)
func flxText(
    _ text: String,
    _ size: CGFloat,
    _ weight: Font.Weight = .regular,
    _ color: Color,
    _ design: Font.Design
) -> AnyView {
    let base = Text(text)
        .font(.system(size: size, weight: weight, design: design))
        .foregroundColor(color)
    return design == .monospaced ? AnyView(base.monospacedDigit()) : AnyView(base)
}

/// System sans-serif text with tabular `.monospacedDigit()` alignment (no slashed monospaced `0`).
@inline(never)
func flxNumericText(
    _ text: String,
    _ size: CGFloat,
    _ weight: Font.Weight = .regular,
    _ color: Color
) -> AnyView {
    AnyView(
        Text(text)
            .font(.system(size: size, weight: weight, design: .default))
            .monospacedDigit()
            .foregroundColor(color)
    )
}

@inline(never)
func flxEdge(_ h: CGFloat, _ v: CGFloat) -> EdgeInsets {
    EdgeInsets(top: v, leading: h, bottom: v, trailing: h)
}

@inline(never)
func flxIcon(
    _ name: String,
    _ size: CGFloat,
    _ weight: Font.Weight = .regular,
    _ color: Color
) -> AnyView {
    AnyView(
        Image(systemName: name)
            .font(.system(size: size, weight: weight))
            .foregroundColor(color)
    )
}

/// Optical-thinning multiplier for ultra-delicate jewelry-refined hairlines matching `flx-design.html`:
/// - 1× (`displayScale < 1.5`): `0.415` -> Dark `0.062` / `0.104`, Light `0.060` / `0.100` on continuous `1.0pt` physical lines
/// - 2×/3× Retina (`displayScale >= 1.5`): `0.80` -> Dark `0.12` / `0.20`, Light `0.116` / `0.192` on exact `0.5pt`/`0.333pt` lines
@inline(__always)
func flxHairlineOpticalScale(_ displayScale: CGFloat) -> Double {
    displayScale < 1.5 ? 0.415 : 0.80
}

struct _FlxPixelBoxSurfaceView: View {
    @Environment(\.displayScale) private var displayScale
    let content: AnyView
    let fill: Color
    let border: Color
    let radius: CGFloat
    let requestedLineWidth: CGFloat
    var ambientShadow: Bool = false

    var body: some View {
        let px: CGFloat = 1.0 / max(displayScale, 1.0)
        let isHairline = requestedLineWidth <= 0.5
        let lw: CGFloat = isHairline ? px : max(requestedLineWidth, px)
        let border = isHairline ? self.border.opacity(flxHairlineOpticalScale(displayScale)) : self.border
        let shape = flxRR(radius)
        content
            .background(fill, in: shape)
            .clipShape(shape)
            .overlay {
                shape.strokeBorder(border, lineWidth: lw)
            }
            .shadow(color: ambientShadow ? Color.black.opacity(0.038) : .clear, radius: ambientShadow ? 1.5 : 0, x: 0, y: ambientShadow ? 1 : 0)
    }
}

struct _FlxPixelCapsuleSurfaceView: View {
    @Environment(\.displayScale) private var displayScale
    let content: AnyView
    let fill: Color
    let border: Color
    let requestedLineWidth: CGFloat

    var body: some View {
        let px: CGFloat = 1.0 / max(displayScale, 1.0)
        let isHairline = requestedLineWidth <= 0.5
        let lw: CGFloat = isHairline ? px : max(requestedLineWidth, px)
        let border = isHairline ? self.border.opacity(flxHairlineOpticalScale(displayScale)) : self.border
        let shape = Capsule(style: .circular)
        content
            .background(fill, in: shape)
            .clipShape(shape)
            .overlay {
                shape.strokeBorder(border, lineWidth: lw)
            }
    }
}

private struct _FlxPixelDividerView: View {
    @Environment(\.displayScale) private var displayScale
    let color: Color
    let vertical: Bool
    let length: CGFloat?

    var body: some View {
        let px: CGFloat = 1.0 / max(displayScale, 1.0)
        let ink = color.opacity(flxHairlineOpticalScale(displayScale))
        if vertical {
            if let length {
                Rectangle().fill(ink).frame(width: px, height: length)
            } else {
                Rectangle().fill(ink).frame(width: px).frame(maxHeight: .infinity)
            }
        } else {
            Rectangle().fill(ink).frame(height: px)
        }
    }
}

@inline(never)
func flxDivider(_ color: Color) -> AnyView {
    AnyView(_FlxPixelDividerView(color: color, vertical: false, length: nil))
}

@inline(never)
func flxVDivider(_ color: Color, height: CGFloat? = nil) -> AnyView {
    AnyView(_FlxPixelDividerView(color: color, vertical: true, length: height))
}
