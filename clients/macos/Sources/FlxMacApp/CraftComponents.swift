// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Minimalist monochrome geometric `flx` emblem matching `AppIcon.icns`.
struct FlxBrandMark: View {
    var size: CGFloat = 18

    var body: some View {
        ZStack {
            flxRR(size * 0.25)
                .fill(Color(hex: 0x161616))
                .overlay {
                    flxRR(size * 0.25)
                        .strokeBorder(Color.white.opacity(0.14), lineWidth: 0.5)
                }

            FlxFlowGlyphShape()
                .stroke(
                    Color(hex: 0xEFEFEF),
                    style: StrokeStyle(
                        lineWidth: max(1.3, size * 0.105),
                        lineCap: .round,
                        lineJoin: .round
                    )
                )
                .padding(size * 0.22)
        }
        .frame(width: size, height: size)
    }
}

struct FlxFlowGlyphShape: Shape {
    func path(in rect: CGRect) -> Path {
        let w = rect.width
        let h = rect.height
        let x0 = rect.minX
        let y0 = rect.minY
        var p = Path()

        p.move(to: CGPoint(x: x0 + w * 0.06, y: y0 + h * 0.58))
        p.addCurve(
            to: CGPoint(x: x0 + w * 0.94, y: y0 + h * 0.34),
            control1: CGPoint(x: x0 + w * 0.34, y: y0 + h * 0.08),
            control2: CGPoint(x: x0 + w * 0.64, y: y0 + h * 0.70)
        )
        p.move(to: CGPoint(x: x0 + w * 0.14, y: y0 + h * 0.78))
        p.addCurve(
            to: CGPoint(x: x0 + w * 0.90, y: y0 + h * 0.60),
            control1: CGPoint(x: x0 + w * 0.42, y: y0 + h * 0.38),
            control2: CGPoint(x: x0 + w * 0.66, y: y0 + h * 0.92)
        )
        return p
    }
}

/// Crisp 6pt flat status indicator dot (zero glow halo, zero infinite animation).
struct CraftStatusDot: View {
    let color: Color
    var size: CGFloat = 6

    var body: some View {
        Circle()
            .fill(color)
            .frame(width: size, height: size)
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

    var body: some View {
        let heights: [CGFloat] = compact ? [4, 6.5, 9] : [4, 7, 10]
        let barW: CGFloat = compact ? 2.0 : 2.2
        let gap: CGFloat = compact ? 1.4 : 1.7

        HStack(alignment: .bottom, spacing: gap) {
            ForEach(0..<3, id: \.self) { idx in
                flxRR(barW / 2)
                    .fill(idx < activeBars ? activeColor : inactiveColor)
                    .frame(width: barW, height: heights[idx])
            }
        }
        .frame(height: heights[2], alignment: .bottom)
    }
}

/// Monochrome low-saturation protocol micro-pill (`6 pt` radius, matching mgo's `USB` pill).
struct CraftProtocolBadge: View {
    let label: String
    let palette: FlxCraftPalette

    var body: some View {
        flxText(label, 10.5, .medium, palette.textSecondary, .rounded)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6, lineWidth: 0.5)
            .ltrTechnicalField()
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

    var body: some View {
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
) -> Text {
    Text(text)
        .font(.system(size: size, weight: weight, design: design))
        .foregroundColor(color)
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
) -> some View {
    Image(systemName: name)
        .font(.system(size: size, weight: weight))
        .foregroundColor(color)
}

@inline(never)
func flxDivider(_ color: Color) -> some View {
    Rectangle()
        .fill(color)
        .frame(height: 0.5)
}
