// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Minimalist monochrome geometric `flx` emblem matching `AppIcon.icns`.
struct FlxBrandMark: View {
    var size: CGFloat = 18

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
                .fill(Color(hex: 0x161922))
                .overlay {
                    RoundedRectangle(cornerRadius: size * 0.25, style: .continuous)
                        .strokeBorder(Color.white.opacity(0.14), lineWidth: 0.5)
                }

            FlxFlowGlyphShape()
                .stroke(
                    Color(hex: 0xF8FAFC),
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
                RoundedRectangle(cornerRadius: barW / 2, style: .continuous)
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
        Text(label)
            .font(.system(size: 10.5, weight: .medium, design: .rounded))
            .foregroundStyle(palette.textSecondary)
            .padding(.horizontal, 7)
            .frame(height: 20)
            .background(palette.badgeFill, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(palette.badgeBorder, lineWidth: 0.5)
            }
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
        let source: [Double]
        if !isActive {
            source = [0.06, 0.06, 0.06, 0.06, 0.06, 0.06, 0.06, 0.06]
        } else if samples.count >= 4 {
            source = samples
        } else {
            source = [0.18, 0.26, 0.22, 0.42, 0.56, 0.48, 0.72, 0.64]
        }
        let maxVal = max(source.max() ?? 1.0, 1.0)
        return source.map { v in
            if !isActive { return 0.06 }
            return min(0.92, max(0.08, v / maxVal))
        }
    }

    var body: some View {
        GeometryReader { geo in
            let w = max(1, geo.size.width)
            let h = max(1, geo.size.height)
            let pts = chartPoints(width: w, height: h)
            let strokeColor = isActive ? palette.chartGreen : palette.textTertiary.opacity(0.32)

            ZStack(alignment: .bottom) {
                if showReferenceBaseline {
                    VStack {
                        Spacer()
                        Rectangle()
                            .fill(palette.hairline)
                            .frame(height: 0.5)
                    }
                }

                if isActive {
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
                }

                polylinePath(points: pts)
                    .stroke(
                        strokeColor,
                        style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round)
                    )
            }
        }
        .ltrTechnicalField()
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
