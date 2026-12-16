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

/// Official dual-theme Youkun squircle emblem matching SSOT `app-icon-light.svg` (porcelain white +
/// charcoal Youkun) and `app-icon-dark.svg` (matte obsidian + silver/white Youkun).
/// Clicking triggers a single-shot 420ms "Breakwater Glide" micro-motion (1.2s throttle, Reduce Motion safe).
struct FlxBrandMark: View {
    var size: CGFloat = 20
    var isDark: Bool = false

    @State private var motionProgress: Double = 0.0

    var body: AnyView {
        flxErase {
        let theme: SolidTheme = isDark ? .dark : .light
        Image(nsImage: FlxYoukunBrand.makeAnimatedApplicationIconImage(for: theme, pixelSize: 64, progress: motionProgress))
            .resizable()
            .interpolation(.high)
            .frame(width: size, height: size)
            .onTapGesture {
                FlxYoukunMotion.runOnce(slot: 1) { p in motionProgress = p }
            }
    }
    }
}

/// Crisp 6pt flat status indicator dot (zero glow halo, zero infinite animation).
struct CraftStatusDot: View {
    let color: Color
    var size: CGFloat = 6

    var body: AnyView {
        flxErase {
        Circle()
            .fill(color)
            .frame(width: size, height: size)
    }
    }
}

/// Precision 3-bar signal strength icon (`< 80 ms` emerald, `< 220 ms` amber, `>= 220 ms` / timeout red).
struct SignalStrengthBars: View {
    let display: NodeLatencyDisplay
    let palette: FlxCraftPalette
    var compact: Bool = false

    private var activeBars: Int {
        switch display {
        case .measured(let ms):
            if ms < 80 { return 3 }
            if ms < 220 { return 2 }
            return 1
        case .timeout:
            return 1
        case .untested:
            return 0
        }
    }

    private var activeColor: Color {
        craftLatencyColor(for: display, palette: palette)
    }

    private var inactiveColor: Color {
        palette.isDark ? Color.white.opacity(0.14) : Color.black.opacity(0.12)
    }

    var body: AnyView {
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
}

/// Monochrome low-saturation protocol micro-pill (`6 pt` radius, matching mgo's `USB` pill).
struct CraftProtocolBadge: View {
    let label: String
    let palette: FlxCraftPalette

    var body: AnyView {
        flxErase {
        flxText(label, 10.5, .medium, palette.textSecondary, .rounded)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
            .ltrTechnicalField()
    }
    }
}

/// Magpie-inspired minimalist crisp `1.5 pt` emerald throughput curve with subtle translucent area wash.
struct SpeedSparklineView: View {
    let samples: [Double]
    let isActive: Bool
    let palette: FlxCraftPalette
    var showReferenceBaseline: Bool = true

    private var normalizedPoints: [Double] {
        TrafficFormatter.normalizedSparklinePoints(
            samples: samples,
            isActive: isActive,
            minPoints: 8
        )
    }

    private var hasNonZeroSignal: Bool {
        TrafficFormatter.hasLiveSparklineSignal(samples: samples, isActive: isActive)
    }

    var body: AnyView {
        flxErase {
        if hasNonZeroSignal {
            GeometryReader { geo in
                let w = max(1, geo.size.width)
                let h = max(1, geo.size.height)
                let pts = chartPoints(width: w, height: h)

                ZStack(alignment: .bottom) {
                    if showReferenceBaseline {
                        VStack {
                            Spacer()
                            flxDivider(palette.hairline)
                        }
                    }

                    polylineAreaPath(points: pts, height: h)
                        .fill(
                            LinearGradient(
                                colors: [
                                    palette.chartGreen.opacity(palette.isDark ? 0.22 : 0.14),
                                    palette.chartGreen.opacity(palette.isDark ? 0.04 : 0.02),
                                    .clear
                                ],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        )

                    polylinePath(points: pts)
                        .stroke(
                            palette.chartGreen,
                            style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round)
                        )
                }
            }
            .ltrTechnicalField()
        } else {
            Color.clear
        }
    }
    }

    private func chartPoints(width: CGFloat, height: CGFloat) -> [CGPoint] {
        let vals = normalizedPoints
        let count = vals.count
        let topPad: CGFloat = 6
        let bottomPad: CGFloat = 2
        let usableH = max(2, height - topPad - bottomPad)
        let usableW = max(2, width - 2)
        return vals.enumerated().map { idx, norm in
            let x = count > 1 ? 1 + (CGFloat(idx) / CGFloat(count - 1)) * usableW : usableW / 2
            let y = topPad + (1.0 - CGFloat(norm)) * usableH
            return CGPoint(x: x, y: y)
        }
    }

    private func polylinePath(points: [CGPoint]) -> Path {
        var path = Path()
        guard let first = points.first else { return path }
        path.move(to: first)
        guard points.count > 1 else { return path }
        for i in 1..<points.count {
            let prev = points[i - 1]
            let curr = points[i]
            let midX = (prev.x + curr.x) * 0.5
            path.addCurve(
                to: curr,
                control1: CGPoint(x: midX, y: prev.y),
                control2: CGPoint(x: midX, y: curr.y)
            )
        }
        return path
    }

    private func polylineAreaPath(points: [CGPoint], height: CGFloat) -> Path {
        var path = polylinePath(points: points)
        guard let first = points.first, let last = points.last else { return path }
        path.addLine(to: CGPoint(x: last.x, y: height))
        path.addLine(to: CGPoint(x: first.x, y: height))
        path.closeSubpath()
        return path
    }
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
func flxText(
    _ text: String,
    _ size: CGFloat,
    _ weight: Font.Weight = .regular,
    _ color: Color,
    _ design: Font.Design = .default
) -> AnyView {
    AnyView(
        Text(text)
            .font(.system(size: size, weight: weight, design: design))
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

@inline(never)
func flxDivider(_ color: Color) -> AnyView {
    AnyView(
        Rectangle()
            .fill(color)
            .frame(height: 0.5)
    )
}
