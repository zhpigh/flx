// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreGraphics
import Foundation

/// Dual-theme visual specification for the official "Eastern Five Spirits · Youkun" (`flx`)
/// brand icon, matching SSOT `app-icon-light.svg` and `app-icon-dark.svg` 1:1.
public struct FlxBrandMarkStyle: Equatable, Sendable {
    public let theme: SolidTheme
    public let bgTopHex: UInt32
    public let bgBottomHex: UInt32
    public let borderHex: UInt32
    public let borderAlpha: Double
    public let secondaryHex: UInt32
    public let primaryHex: UInt32

    /// Porcelain white squircle (`#FFFFFF -> #EBEBEB`) + subtle dark rim + charcoal Youkun (`app-icon-light.svg`).
    public static let light = FlxBrandMarkStyle(
        theme: .light,
        bgTopHex: 0xFFFFFF,
        bgBottomHex: 0xEBEBEB,
        borderHex: 0x000000,
        borderAlpha: 0.10,
        secondaryHex: 0x787878,
        primaryHex: 0x141414
    )

    /// Matte obsidian squircle (`#1C1C1C -> #0E0E0E`) + subtle light rim + silver/white Youkun (`app-icon-dark.svg`).
    public static let dark = FlxBrandMarkStyle(
        theme: .dark,
        bgTopHex: 0x1C1C1C,
        bgBottomHex: 0x0E0E0E,
        borderHex: 0xFFFFFF,
        borderAlpha: 0.12,
        secondaryHex: 0xA6A6A6,
        primaryHex: 0xF7F7F7
    )

    public static func resolve(for theme: SolidTheme) -> FlxBrandMarkStyle {
        theme == .dark ? .dark : .light
    }
}

/// Canonical pure-vector Youkun geometry & dual-theme AppKit icon renderer (`512x512` SVG grid).
public enum FlxYoukunBrand {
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

    private static let dorsalBleedData =
        "M304 205L372 205L371 215L348 217L330 218L315 215Z"

    public static let secondaryPath: CGPath = parseSvgPath(secondaryData)
    private static let dorsalBleedPath: CGPath = parseSvgPath(dorsalBleedData)
    public static let bodyPath: CGPath = parseSvgPath(bodyData)
    public static let crestPath: CGPath = parseSvgPath(crestData)
    public static var primaryPath: CGPath {
        let p = CGMutablePath()
        p.addPath(bodyPath)
        p.addPath(crestPath)
        return p
    }

    private static let cacheLock = NSLock()
    private static var iconCache: [Int: NSImage] = [:]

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
            if b == 0x4D {
                path.move(to: CGPoint(x: nextNum(), y: nextNum()))
            } else if b == 0x4C {
                path.addLine(to: CGPoint(x: nextNum(), y: nextNum()))
            } else if b == 0x43 {
                let c1 = CGPoint(x: nextNum(), y: nextNum())
                let c2 = CGPoint(x: nextNum(), y: nextNum())
                let end = CGPoint(x: nextNum(), y: nextNum())
                path.addCurve(to: end, control1: c1, control2: c2)
            } else if b == 0x5A {
                path.closeSubpath()
            }
        }
        return path
    }

    private static func cgColor(_ hex: UInt32, alpha: Double = 1.0, space: CGColorSpace) -> CGColor {
        let r = CGFloat((hex >> 16) & 0xFF) / 255.0
        let g = CGFloat((hex >> 8) & 0xFF) / 255.0
        let b = CGFloat(hex & 0xFF) / 255.0
        return CGColor(colorSpace: space, components: [r, g, b, CGFloat(alpha)])
            ?? CGColor(srgbRed: r, green: g, blue: b, alpha: CGFloat(alpha))
    }

    /// Renders a crisp antialiased macOS runtime application icon (`NSApp.applicationIconImage`)
    /// matching `app-icon-light.svg` or `app-icon-dark.svg` and caches it per theme & pixel size.
    public static func makeApplicationIconImage(for theme: SolidTheme, pixelSize: Int = 256) -> NSImage {
        let dim = max(32, pixelSize)
        let key = (dim << 1) | (theme == .dark ? 1 : 0)
        cacheLock.lock()
        if let cached = iconCache[key] {
            cacheLock.unlock()
            return cached
        }
        cacheLock.unlock()

        let img = renderIconImage(for: theme, pixelSize: dim, progress: 0.0)
        cacheLock.lock()
        iconCache[key] = img
        cacheLock.unlock()
        return img
    }

    /// Renders a single frame of the official 420ms Youkun click micro-motion (0.0 & 1.0 are pixel-identical to static).
    public static func makeAnimatedApplicationIconImage(for theme: SolidTheme, pixelSize: Int = 256, progress: Double) -> NSImage {
        let clamped = max(0.0, min(1.0, progress))
        if clamped <= 0.0001 || clamped >= 0.9999 {
            return makeApplicationIconImage(for: theme, pixelSize: pixelSize)
        }
        return renderIconImage(for: theme, pixelSize: max(32, pixelSize), progress: clamped)
    }

    /// Renders a single frame CGImage of the official 420ms Youkun click micro-motion
    /// in explicit sRGB space (0.0 & 1.0 reuse the exact cached static icon image).
    @inline(never)
    public static func makeAnimatedIconCGImage(for theme: SolidTheme, pixelSize: Int = 256, progress: Double) -> CGImage? {
        let dim = max(32, pixelSize)
        let clamped = max(0.0, min(1.0, progress))
        if clamped <= 0.0001 || clamped >= 0.9999 {
            let img = makeApplicationIconImage(for: theme, pixelSize: dim)
            if let rep = img.representations.compactMap({ $0 as? NSBitmapImageRep }).first,
               let cgImg = rep.cgImage {
                return cgImg
            }
        }
        return renderIconCGImage(for: theme, pixelSize: dim, progress: clamped)
    }

    @inline(never)
    private static func renderIconCGImage(for theme: SolidTheme, pixelSize dim: Int, progress: Double) -> CGImage? {
        let style = FlxBrandMarkStyle.resolve(for: theme)
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: nil, width: dim, height: dim, bitsPerComponent: 8, bytesPerRow: dim * 4,
            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            return nil
        }
        drawIcon(in: ctx, size: CGFloat(dim), style: style, space: space, progress: progress)
        return ctx.makeImage()
    }

    @inline(never)
    private static func renderIconImage(for theme: SolidTheme, pixelSize dim: Int, progress: Double) -> NSImage {
        let img = NSImage(size: NSSize(width: CGFloat(dim) / 2.0, height: CGFloat(dim) / 2.0))
        if let cgImg = renderIconCGImage(for: theme, pixelSize: dim, progress: progress) {
            let rep = NSBitmapImageRep(cgImage: cgImg)
            rep.size = img.size
            img.addRepresentation(rep)
        }
        img.accessibilityDescription = "flx"
        return img
    }

    public static func drawIcon(in ctx: CGContext, size s: CGFloat, style: FlxBrandMarkStyle, space: CGColorSpace, progress: Double) {
        ctx.setAllowsAntialiasing(true)
        ctx.setShouldAntialias(true)
        ctx.interpolationQuality = .high
        ctx.saveGState()
        ctx.translateBy(x: 0, y: s)
        ctx.scaleBy(x: s / 512.0, y: -s / 512.0)

        let box = CGRect(x: 16, y: 16, width: 480, height: 480)
        let squircle = CGPath(roundedRect: box, cornerWidth: 108, cornerHeight: 108, transform: nil)
        ctx.saveGState()
        ctx.addPath(squircle)
        ctx.clip()
        let gradColors = [cgColor(style.bgTopHex, space: space), cgColor(style.bgBottomHex, space: space)] as CFArray
        if let grad = CGGradient(colorsSpace: space, colors: gradColors, locations: [0.0, 1.0]) {
            ctx.drawLinearGradient(grad, start: CGPoint(x: 256, y: 16), end: CGPoint(x: 256, y: 496), options: [])
        }
        drawYoukunLayers(
            in: ctx,
            secondaryColor: cgColor(style.secondaryHex, space: space),
            primaryColor: cgColor(style.primaryHex, space: space),
            progress: progress
        )
        ctx.restoreGState()

        ctx.addPath(squircle)
        ctx.setStrokeColor(cgColor(style.borderHex, alpha: style.borderAlpha, space: space))
        ctx.setLineWidth(max(2.0, 512.0 / s))
        ctx.strokePath()
        ctx.restoreGState()
    }

    @inline(never)
    private static func drawYoukunLayers(in ctx: CGContext, secondaryColor: CGColor, primaryColor: CGColor, progress: Double) {
        let p = max(0.0, min(1.0, progress))
        let isDynamic = p > 0.0001 && p < 0.9999
        let pose = FlxYoukunMotion.sample(progress: p)
        ctx.saveGState()
        applyPivotTransform(ctx, px: 256, py: 268, tx: pose.wholeTx, ty: pose.wholeTy, deg: pose.wholeDeg, scale: pose.wholeScale)

        ctx.saveGState()
        applyPivotTransform(ctx, px: 344, py: 214, tx: 0, ty: pose.finTy, deg: pose.finDeg, scale: 1.0)
        if isDynamic {
            let lift = max(0.0, min(1.0, pose.finDeg / 11.0))
            if lift > 0.01 {
                ctx.saveGState()
                ctx.translateBy(x: lift * 8.0, y: lift * 7.0)
                ctx.addPath(dorsalBleedPath)
                ctx.setFillColor(secondaryColor)
                ctx.fillPath()
                ctx.restoreGState()
            }
        }
        ctx.addPath(secondaryPath)
        ctx.setFillColor(secondaryColor)
        ctx.fillPath(using: .evenOdd)
        ctx.restoreGState()

        ctx.addPath(bodyPath)
        ctx.setFillColor(primaryColor)
        ctx.fillPath(using: .evenOdd)

        ctx.saveGState()
        applyPivotTransform(ctx, px: 356, py: 224, tx: pose.crestTx, ty: 0, deg: pose.crestDeg, scale: 1.0)
        ctx.addPath(crestPath)
        ctx.setFillColor(primaryColor)
        ctx.fillPath(using: .evenOdd)
        ctx.restoreGState()

        ctx.restoreGState()
    }

    @inline(never)
    private static func applyPivotTransform(_ ctx: CGContext, px: CGFloat, py: CGFloat, tx: CGFloat, ty: CGFloat, deg: CGFloat, scale: CGFloat) {
        if tx == 0 && ty == 0 && deg == 0 && scale == 1.0 { return }
        ctx.translateBy(x: px + tx, y: py + ty)
        if deg != 0 { ctx.rotate(by: deg * .pi / 180.0) }
        if scale != 1.0 { ctx.scaleBy(x: scale, y: scale) }
        ctx.translateBy(x: -px, y: -py)
    }

    /// Renders the monochrome menu bar template icon (`mark-mono.svg`, `isTemplate = true`).
    public static func makeMenuBarTemplateImage(active: Bool = true, progress: Double = 0.0) -> NSImage {
        let dim: CGFloat = 22
        let img = NSImage(size: NSSize(width: dim, height: dim), flipped: true) { rect in
            guard let ctx = NSGraphicsContext.current?.cgContext else { return false }
            let scale = min(rect.width, rect.height) / 512.0
            ctx.saveGState()
            ctx.setAllowsAntialiasing(true)
            ctx.setShouldAntialias(true)
            ctx.scaleBy(x: scale, y: scale)
            let primaryAlpha: CGFloat = active ? 1.0 : 0.65
            drawYoukunLayers(
                in: ctx,
                secondaryColor: NSColor.black.withAlphaComponent(primaryAlpha * 0.54).cgColor,
                primaryColor: NSColor.black.withAlphaComponent(primaryAlpha).cgColor,
                progress: progress
            )
            ctx.restoreGState()
            return true
        }
        img.isTemplate = true
        img.accessibilityDescription = "flx"
        return img
    }
}

/// Single authoritative Dock icon theme state synchronizing `NSApp.applicationIconImage`
/// and `NSApp.dockTile.display()` strictly from macOS system appearance (decoupled from in-app window theme).
@MainActor
public final class FlxRuntimeAppIconSync {
    public static let shared = FlxRuntimeAppIconSync()

    public private(set) var lastAppliedTheme: SolidTheme?
    public private(set) var currentStaticIconImage: NSImage?
    public private(set) var syncGeneration: UInt64 = 0
    private var lockedMotionTheme: SolidTheme?
    private var pendingThemeAfterMotion: SolidTheme?
    private let applyIcon: @MainActor (NSImage) -> Void

    /// Single authoritative Dock icon theme shared by static `applicationIconImage` and motion frames.
    public var dockIconTheme: SolidTheme {
        lockedMotionTheme ?? lastAppliedTheme ?? .dark
    }

    /// Explicit boolean theme flag (`true` for obsidian dark, `false` for porcelain light).
    public var isDark: Bool {
        dockIconTheme == .dark
    }

    public init(applyIcon: @escaping @MainActor (NSImage) -> Void = { image in
        guard let app = NSApp else { return }
        app.applicationIconImage = image
        if app.dockTile.contentView == nil {
            app.dockTile.display()
        }
    }) {
        self.applyIcon = applyIcon
    }

    @discardableResult
    public func sync(for theme: SolidTheme, force: Bool = false) -> Bool {
        if let locked = lockedMotionTheme {
            pendingThemeAfterMotion = (theme == locked) ? nil : theme
            return false
        }
        syncGeneration &+= 1
        guard force || lastAppliedTheme != theme || currentStaticIconImage == nil else { return false }
        let icon = FlxYoukunBrand.makeApplicationIconImage(for: theme)
        currentStaticIconImage = icon
        lastAppliedTheme = theme
        applyIcon(icon)
        return true
    }

    @discardableResult
    internal func beginMotionLock(theme: SolidTheme) -> SolidTheme {
        syncGeneration &+= 1
        let icon = FlxYoukunBrand.makeApplicationIconImage(for: theme)
        currentStaticIconImage = icon
        lastAppliedTheme = theme
        lockedMotionTheme = theme
        pendingThemeAfterMotion = nil
        applyIcon(icon)
        return theme
    }

    internal func ensureStaticIconBeforeTileClear(for theme: SolidTheme) {
        let icon = FlxYoukunBrand.makeApplicationIconImage(for: theme)
        currentStaticIconImage = icon
        lastAppliedTheme = theme
        applyIcon(icon)
    }

    internal func finishMotionLock() -> SolidTheme? {
        lockedMotionTheme = nil
        let pending = pendingThemeAfterMotion
        pendingThemeAfterMotion = nil
        return pending
    }
}
