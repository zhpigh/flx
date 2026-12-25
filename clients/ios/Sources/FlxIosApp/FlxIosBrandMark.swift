// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(SwiftUI)
import CoreGraphics
import SwiftUI

/// Official "Eastern Five Spirits · Youkun" (`flx`) pure-vector geometric brand mark
/// aligned 1:1 with SSOT `app-icon.svg` and `mark-mono.svg` on the canonical `512x512` grid.
public enum FlxIosYoukunGeometry {
    private static let secondaryData =
        "M350 123C353 126 357 127 361 132C365 136 371 141 373 150C377 163 380 190 383 209" +
        "C380 212 379 217 374 218C366 220 344 220 335 220C328 220 325 220 319 216" +
        "C313 213 304 205 297 199C309 189 324 179 333 167C342 154 344 137 350 123Z"

    private static let bodyData =
        "M417 242C406 254 397 269 383 281C368 293 347 306 331 314C315 322 302 325 284 329" +
        "C266 333 246 330 223 338C201 346 167 368 149 376C137 382 126 384 117 386" +
        "C108 388 102 388 94 389C107 384 120 381 133 375C146 368 162 358 173 350" +
        "C183 342 188 336 194 326C200 317 204 305 206 294C209 283 209 274 206 262" +
        "C204 250 198 234 191 222C184 210 175 199 164 189C153 180 138 172 126 165" +
        "C132 163 138 160 146 159C154 158 164 158 175 159C187 160 204 163 216 167" +
        "C228 172 237 176 250 184C266 195 300 222 317 233C330 241 341 245 352 248" +
        "C364 251 376 252 387 251C398 250 407 245 417 242Z"

    private static let crestData =
        "M315 211C324 212 331 215 342 215C353 215 372 212 382 213C391 214 397 221 403 222" +
        "C407 224 411 224 415 224C408 228 403 233 394 234C385 236 372 236 362 235" +
        "C353 233 346 230 339 226C331 223 322 217 315 212L315 211Z"

    public static let secondaryPath: CGPath = parseSvgPath(secondaryData)
    public static let bodyPath: CGPath = parseSvgPath(bodyData)
    public static let crestPath: CGPath = parseSvgPath(crestData)
    public static let primaryPath: CGPath = parseSvgPath(bodyData + " " + crestData)

    private static func parseSvgPath(_ d: String) -> CGPath {
        let bytes = Array(d.utf8)
        let count = bytes.count
        var i = 0
        func nextNum() -> CGFloat {
            while i < count && bytes[i] == 0x20 { i += 1 }
            var v = 0
            while i < count && bytes[i] >= 0x30 && bytes[i] <= 0x39 {
                v = v * 10 + Int(bytes[i] - 0x30)
                i += 1
            }
            return CGFloat(v)
        }
        let path = CGMutablePath()
        while i < count {
            let b = bytes[i]
            if b == 0x20 { i += 1; continue }
            i += 1
            if b == 0x4D { path.move(to: CGPoint(x: nextNum(), y: nextNum())) }
            else if b == 0x4C { path.addLine(to: CGPoint(x: nextNum(), y: nextNum())) }
            else if b == 0x43 {
                let c1 = CGPoint(x: nextNum(), y: nextNum())
                let c2 = CGPoint(x: nextNum(), y: nextNum())
                path.addCurve(to: CGPoint(x: nextNum(), y: nextNum()), control1: c1, control2: c2)
            } else if b == 0x5A { path.closeSubpath() }
        }
        return path
    }
}

private enum FlxIosYoukunLayer {
    case dorsalFin
    case body
    case crest
}

private struct FlxIosYoukunShape: Shape {
    let layer: FlxIosYoukunLayer
    func path(in rect: CGRect) -> Path {
        let t = CGAffineTransform(translationX: rect.minX, y: rect.minY)
            .scaledBy(x: rect.width / 512.0, y: rect.height / 512.0)
        let cg: CGPath
        switch layer {
        case .dorsalFin: cg = FlxIosYoukunGeometry.secondaryPath
        case .body: cg = FlxIosYoukunGeometry.bodyPath
        case .crest: cg = FlxIosYoukunGeometry.crestPath
        }
        return Path(cg).applying(t)
    }
}

/// Official dual-theme "Eastern Five Spirits · Youkun" (`flx`) pure-vector geometric brand mark
/// with SSOT §5 420ms "Breakwater Glide" launch/tap micro-motion (1.2s throttle, Reduce Motion safe).
public struct FlxIosBrandMark: View {
    public var size: CGFloat
    public var isDark: Bool
    public var playOnAppear: Bool

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.displayScale) private var displayScale
    @State private var surged: Bool = false
    @State private var lastTriggeredAt: TimeInterval = -10.0

    public init(size: CGFloat = 24, isDark: Bool = false, playOnAppear: Bool = true) {
        self.size = size
        self.isDark = isDark
        self.playOnAppear = playOnAppear
    }

    public var body: some View {
        let inset = size * (16.0 / 512.0)
        let radius = size * (108.0 / 512.0)
        let scaleUnit = size / 512.0
        let bgTop = isDark
            ? Color(.sRGB, red: 28.0 / 255.0, green: 28.0 / 255.0, blue: 28.0 / 255.0, opacity: 1.0)
            : Color(.sRGB, red: 1.0, green: 1.0, blue: 1.0, opacity: 1.0)
        let bgBottom = isDark
            ? Color(.sRGB, red: 14.0 / 255.0, green: 14.0 / 255.0, blue: 14.0 / 255.0, opacity: 1.0)
            : Color(.sRGB, red: 235.0 / 255.0, green: 235.0 / 255.0, blue: 235.0 / 255.0, opacity: 1.0)
        let border = isDark ? Color.white.opacity(0.12) : Color.black.opacity(0.10)
        let secondary = isDark
            ? Color(.sRGB, red: 166.0 / 255.0, green: 166.0 / 255.0, blue: 166.0 / 255.0, opacity: 1.0)
            : Color(.sRGB, red: 120.0 / 255.0, green: 120.0 / 255.0, blue: 120.0 / 255.0, opacity: 1.0)
        let primary = isDark
            ? Color(.sRGB, red: 247.0 / 255.0, green: 247.0 / 255.0, blue: 247.0 / 255.0, opacity: 1.0)
            : Color(.sRGB, red: 20.0 / 255.0, green: 20.0 / 255.0, blue: 20.0 / 255.0, opacity: 1.0)
        let ease = Animation.timingCurve(0.22, 1.0, 0.36, 1.0, duration: 0.21)

        ZStack {
            RoundedRectangle(cornerRadius: radius, style: .continuous)
                .fill(LinearGradient(colors: [bgTop, bgBottom], startPoint: .top, endPoint: .bottom))
                .overlay(
                    RoundedRectangle(cornerRadius: radius, style: .continuous)
                        .strokeBorder(border, lineWidth: max(1.0 / max(displayScale, 1.0), size * (2.0 / 512.0)))
                )
                .padding(inset)

            ZStack {
                FlxIosYoukunShape(layer: .dorsalFin)
                    .fill(secondary, style: FillStyle(eoFill: true))
                    .rotationEffect(.degrees(surged ? 11.0 : 0.0), anchor: UnitPoint(x: 344.0 / 512.0, y: 214.0 / 512.0))
                    .offset(y: surged ? -4.0 * scaleUnit : 0)

                FlxIosYoukunShape(layer: .body)
                    .fill(primary, style: FillStyle(eoFill: true))

                FlxIosYoukunShape(layer: .crest)
                    .fill(primary, style: FillStyle(eoFill: true))
                    .rotationEffect(.degrees(surged ? -4.5 : 0.0), anchor: UnitPoint(x: 356.0 / 512.0, y: 224.0 / 512.0))
                    .offset(x: surged ? 5.0 * scaleUnit : 0)
            }
            .scaleEffect(surged ? 1.028 : 1.0, anchor: UnitPoint(x: 256.0 / 512.0, y: 268.0 / 512.0))
            .rotationEffect(.degrees(surged ? -3.5 : 0.0), anchor: UnitPoint(x: 256.0 / 512.0, y: 268.0 / 512.0))
            .offset(x: surged ? 12.0 * scaleUnit : 0, y: surged ? -8.0 * scaleUnit : 0)
            .animation(ease, value: surged)
        }
        .frame(width: size, height: size)
        .onAppear { if playOnAppear { triggerOnce() } }
        .onTapGesture { triggerOnce() }
    }

    private func triggerOnce() {
        guard !reduceMotion else { return }
        let now = ProcessInfo.processInfo.systemUptime
        guard (now - lastTriggeredAt) >= 1.2 else { return }
        lastTriggeredAt = now
        surged = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.16) {
            surged = false
        }
    }
}
#endif
