// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Official "Eastern Five Spirits · Youkun" (`flx`) pure-vector geometric brand mark
/// matching SSOT `app-icon.svg` and `mark-mono.svg` on the canonical `512x512` grid.
enum FlxYoukunMark {
    private static let secondaryData =
        "M350 123C353 126 357 127 361 132C365 136 371 141 373 150C377 163 380 190 383 209" +
        "C380 212 379 217 374 218C366 220 344 220 335 220C328 220 325 220 319 216" +
        "C313 213 304 205 297 199C309 189 324 179 333 167C342 154 344 137 350 123Z"

    private static let primaryData =
        "M417 242C406 254 397 269 383 281C368 293 347 306 331 314C315 322 302 325 284 329" +
        "C266 333 246 330 223 338C201 346 167 368 149 376C137 382 126 384 117 386" +
        "C108 388 102 388 94 389C107 384 120 381 133 375C146 368 162 358 173 350" +
        "C183 342 188 336 194 326C200 317 204 305 206 294C209 283 209 274 206 262" +
        "C204 250 198 234 191 222C184 210 175 199 164 189C153 180 138 172 126 165" +
        "C132 163 138 160 146 159C154 158 164 158 175 159C187 160 204 163 216 167" +
        "C228 172 237 176 250 184C266 195 300 222 317 233C330 241 341 245 352 248" +
        "C364 251 376 252 387 251C398 250 407 245 417 242Z " +
        "M315 211C324 212 331 215 342 215C353 215 372 212 382 213C391 214 397 221 403 222" +
        "C407 224 411 224 415 224C408 228 403 233 394 234C385 236 372 236 362 235" +
        "C353 233 346 230 339 226C331 223 322 217 315 212L315 211Z"

    static let secondaryPath: CGPath = parseSvgPath(secondaryData)
    static let primaryPath: CGPath = parseSvgPath(primaryData)

    private static func parseSvgPath(_ d: String) -> CGPath {
        let bytes = Array(d.utf8)
        let count = bytes.count
        var i = 0
        func nextNum() -> CGFloat {
            while i < count && bytes[i] == 0x20 { i += 1 }
            var val = 0
            while i < count && bytes[i] >= 0x30 && bytes[i] <= 0x39 {
                val = val * 10 + Int(bytes[i] - 0x30)
                i += 1
            }
            return CGFloat(val)
        }
        let path = CGMutablePath()
        while i < count {
            let b = bytes[i]
            if b == 0x20 { i += 1; continue }
            i += 1
            if b == 0x4D { // M
                path.move(to: CGPoint(x: nextNum(), y: nextNum()))
            } else if b == 0x4C { // L
                path.addLine(to: CGPoint(x: nextNum(), y: nextNum()))
            } else if b == 0x43 { // C
                let c1 = CGPoint(x: nextNum(), y: nextNum())
                let c2 = CGPoint(x: nextNum(), y: nextNum())
                let end = CGPoint(x: nextNum(), y: nextNum())
                path.addCurve(to: end, control1: c1, control2: c2)
            } else if b == 0x5A { // Z
                path.closeSubpath()
            }
        }
        return path
    }

    static func makeMenuBarTemplateImage(active: Bool = true) -> NSImage {
        let dim: CGFloat = 22
        let img = NSImage(size: NSSize(width: dim, height: dim), flipped: true) { rect in
            guard let ctx = NSGraphicsContext.current?.cgContext else { return false }
            let scale = min(rect.width, rect.height) / 512.0
            ctx.saveGState()
            ctx.setAllowsAntialiasing(true)
            ctx.setShouldAntialias(true)
            ctx.scaleBy(x: scale, y: scale)
            let primaryAlpha: CGFloat = active ? 1.0 : 0.65
            ctx.setFillColor(NSColor.black.withAlphaComponent(primaryAlpha * 0.54).cgColor)
            ctx.addPath(secondaryPath)
            ctx.fillPath(using: .evenOdd)
            ctx.setFillColor(NSColor.black.withAlphaComponent(primaryAlpha).cgColor)
            ctx.addPath(primaryPath)
            ctx.fillPath(using: .evenOdd)
            ctx.restoreGState()
            return true
        }
        img.isTemplate = true
        img.accessibilityDescription = "flx"
        return img
    }
}

/// Official matte obsidian squircle + Youkun pure-vector emblem matching `AppIcon.icns` (`app-icon.svg`).
struct FlxBrandMark: View {
    var size: CGFloat = 20

    var body: some View {
        let inset = size * (16.0 / 512.0)
        let radius = size * (108.0 / 512.0)
        ZStack {
            flxRR(radius)
                .fill(
                    LinearGradient(
                        colors: [Color(hex: 0x1C1C1C), Color(hex: 0x0E0E0E)],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
                .overlay {
                    flxRR(radius)
                        .strokeBorder(Color.white.opacity(0.11), lineWidth: max(0.5, size * (2.0 / 512.0)))
                }
                .padding(inset)

            FlxYoukunPathShape(isSecondary: true)
                .fill(Color(hex: 0xA6A6A6), style: FillStyle(eoFill: true))

            FlxYoukunPathShape(isSecondary: false)
                .fill(Color(hex: 0xF7F7F7), style: FillStyle(eoFill: true))
        }
        .frame(width: size, height: size)
    }
}

private struct FlxYoukunPathShape: Shape {
    let isSecondary: Bool

    func path(in rect: CGRect) -> Path {
        let t = CGAffineTransform(translationX: rect.minX, y: rect.minY)
            .scaledBy(x: rect.width / 512.0, y: rect.height / 512.0)
        return Path(isSecondary ? FlxYoukunMark.secondaryPath : FlxYoukunMark.primaryPath).applying(t)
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
