// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreGraphics
import Foundation

/// Exact SSOT §5 Youkun 420ms "Breakwater Glide" keyframe pose on the canonical 512x512 grid.
public struct FlxYoukunMotionPose: FlxTestEquatable {
    public let wholeTx: CGFloat
    public let wholeTy: CGFloat
    public let wholeDeg: CGFloat
    public let wholeScale: CGFloat
    public let finDeg: CGFloat
    public let finTy: CGFloat
    public let crestTx: CGFloat
    public let crestDeg: CGFloat
}

/// Exact SSOT §5 evaluator:
/// - Impulse (`0% -> peak`): `cubic-bezier(0.22, 1, 0.36, 1)`
/// - Glide-back (`peak -> rebound`): ease-in-out `cubic-bezier(0.45, 0, 0.55, 1)`
/// - Crest synced to `34%` peak with dorsal fin (eliminating mid-frame seam gap)
/// - `420ms`, `1.2s` throttle, Reduce Motion safe, 0% idle CPU.
public enum FlxYoukunMotion {
    public static let durationSeconds: TimeInterval = 0.42
    public static let throttleSeconds: TimeInterval = 1.2

    @inline(never)
    public static func cubicBezier(_ x: Double, _ x1: Double, _ y1: Double, _ x2: Double, _ y2: Double) -> Double {
        let cx = max(0.0, min(1.0, x))
        var t = cx
        for _ in 0..<6 {
            let mt = 1.0 - t
            let bx = 3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t
            let dbx = 3.0 * mt * mt * x1 + 6.0 * mt * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2)
            if abs(dbx) < 1e-6 { break }
            t = max(0.0, min(1.0, t - (bx - cx) / dbx))
        }
        let mt = 1.0 - t
        return 3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t
    }

    public static func cubicBezierOutQuint(_ x: Double) -> Double {
        cubicBezier(x, 0.22, 1.0, 0.36, 1.0)
    }

    @inline(never)
    private static func seg(_ p: Double, _ t0: Double, _ v0: Double, _ t1: Double, _ v1: Double, _ easeInOut: Bool) -> CGFloat {
        let u = (p - t0) / max(1e-6, t1 - t0)
        let e = easeInOut ? cubicBezier(u, 0.45, 0.0, 0.55, 1.0) : cubicBezier(u, 0.22, 1.0, 0.36, 1.0)
        return CGFloat(v0 + (v1 - v0) * e)
    }

    @inline(never)
    private static func eval4(_ p: Double, _ base: Double, _ t1: Double, _ v1: Double, _ t2: Double, _ v2: Double) -> CGFloat {
        if p <= t1 { return seg(p, 0, base, t1, v1, false) }
        if p <= t2 { return seg(p, t1, v1, t2, v2, true) }
        return seg(p, t2, v2, 1, base, false)
    }

    @inline(never)
    public static func sample(progress: Double) -> FlxYoukunMotionPose {
        let p = max(0.0, min(1.0, progress))
        if p <= 0.0001 || p >= 0.9999 {
            return FlxYoukunMotionPose(wholeTx: 0, wholeTy: 0, wholeDeg: 0, wholeScale: 1, finDeg: 0, finTy: 0, crestTx: 0, crestDeg: 0)
        }
        return FlxYoukunMotionPose(
            wholeTx: eval4(p, 0, 0.38, 12, 0.72, -2.5),
            wholeTy: eval4(p, 0, 0.38, -8, 0.72, 1.5),
            wholeDeg: eval4(p, 0, 0.38, -3.5, 0.72, 0.9),
            wholeScale: eval4(p, 1, 0.38, 1.028, 0.72, 0.996),
            finDeg: eval4(p, 0, 0.34, 11, 0.70, -2.5),
            finTy: eval4(p, 0, 0.34, -4, 0.70, 1),
            crestTx: eval4(p, 0, 0.34, 5, 0.70, -1),
            crestDeg: eval4(p, 0, 0.34, -4.5, 0.70, 0.8)
        )
    }

    @MainActor
    fileprivate static var lastDockTrigger: TimeInterval = -10.0
    @MainActor
    private static var lastBrandTrigger: TimeInterval = -10.0
    @MainActor
    private static var lastMenuTrigger: TimeInterval = -10.0

    /// Shared single-shot 30fps driver (Reduce Motion + 1.2s throttle + 0% idle CPU after 420ms).
    /// Passes explicit `(progress, finished)` so a zero-elapsed first frame (`progress == 0.0`)
    /// can never be confused with completion.
    @MainActor
    @discardableResult
    @inline(never)
    public static func runOnce(
        slot: Int,
        nowProvider: @escaping @MainActor () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
        onFrame: @escaping @MainActor (Double, Bool) -> Void
    ) -> Bool {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return false }
        let start = nowProvider()
        let prev = slot == 0 ? lastDockTrigger : (slot == 1 ? lastBrandTrigger : lastMenuTrigger)
        guard (start - prev) >= throttleSeconds else { return false }
        if slot == 0 { lastDockTrigger = start }
        else if slot == 1 { lastBrandTrigger = start }
        else { lastMenuTrigger = start }
        let timer = Timer(timeInterval: 1.0 / 30.0, repeats: true) { timer in
            MainActor.assumeIsolated {
                let raw = (nowProvider() - start) / durationSeconds
                if raw >= 1.0 {
                    timer.invalidate()
                    onFrame(0.0, true)
                } else {
                    onFrame(max(0.0, raw), false)
                }
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        return true
    }
}

/// Unwindowed-safe Dock tile view that draws strictly from an explicit `dockIconTheme`
/// (`isDark: Bool`) in sRGB CoreGraphics space and NEVER queries implicit `effectiveAppearance`
/// or `NSAppearance.currentDrawing()`.
public final class FlxDockTileView: NSView {
    public let dockIconTheme: SolidTheme
    public var isDark: Bool { dockIconTheme == .dark }
    public var progress: Double {
        didSet { needsDisplay = true }
    }
    private let pixelSize: Int

    public init(
        frame: NSRect = NSRect(x: 0, y: 0, width: 128, height: 128),
        dockIconTheme: SolidTheme,
        progress: Double = 0.0,
        pixelSize: Int = 256
    ) {
        self.dockIconTheme = dockIconTheme
        self.progress = progress
        self.pixelSize = max(32, pixelSize)
        super.init(frame: frame)
        self.appearance = NSAppearance(named: dockIconTheme == .dark ? .darkAqua : .aqua)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    public override var isOpaque: Bool { false }

    public override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext,
              let cgImg = FlxYoukunBrand.makeAnimatedIconCGImage(for: dockIconTheme, pixelSize: pixelSize, progress: progress) else {
            return
        }
        let side = min(bounds.width, bounds.height)
        let rect = CGRect(
            x: bounds.midX - side * 0.5,
            y: bounds.midY - side * 0.5,
            width: side,
            height: side
        )
        ctx.saveGState()
        ctx.clear(bounds)
        ctx.interpolationQuality = .high
        ctx.draw(cgImg, in: rect)
        ctx.restoreGState()
    }
}

/// Single-shot 420ms Dock tile micro-motion driver (30fps, 1.2s throttle, Reduce Motion safe, 0% idle CPU).
/// Locks the single authoritative `dockIconTheme` across pre-click static icon, every motion frame,
/// and post-motion static restoration so the icon backdrop never flashes light/dark.
@MainActor
public final class FlxDockMotionPlayer {
    public static let shared = FlxDockMotionPlayer()

    public private(set) var activeTileView: FlxDockTileView?
    public private(set) var activeLockedTheme: SolidTheme?

    private let iconSync: FlxRuntimeAppIconSync
    private let setContentView: @MainActor (NSView?) -> Void
    private let displayTile: @MainActor () -> Void
    private let tileSize: @MainActor () -> NSSize
    private var resolveLiveTheme: @MainActor () -> SolidTheme

    public init(
        iconSync: FlxRuntimeAppIconSync = .shared,
        setContentView: @escaping @MainActor (NSView?) -> Void = { view in
            NSApp?.dockTile.contentView = view
        },
        displayTile: @escaping @MainActor () -> Void = {
            NSApp?.dockTile.display()
        },
        tileSize: @escaping @MainActor () -> NSSize = {
            NSApp?.dockTile.size ?? NSSize(width: 128, height: 128)
        },
        resolveLiveTheme: @escaping @MainActor () -> SolidTheme = {
            SystemAppearanceResolver.currentTheme()
        }
    ) {
        self.iconSync = iconSync
        self.setContentView = setContentView
        self.displayTile = displayTile
        self.tileSize = tileSize
        self.resolveLiveTheme = resolveLiveTheme
    }

    public func setLiveThemeResolver(_ resolver: @escaping @MainActor () -> SolidTheme) {
        self.resolveLiveTheme = resolver
    }

    public func canTrigger(
        now: TimeInterval = ProcessInfo.processInfo.systemUptime,
        reduceMotion: Bool = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    ) -> Bool {
        activeTileView == nil && !reduceMotion && (now - FlxYoukunMotion.lastDockTrigger) >= FlxYoukunMotion.throttleSeconds
    }

    @discardableResult
    public func beginMotionSession(for theme: SolidTheme? = nil, pixelSize: Int = 256) -> FlxDockTileView {
        let lockedTheme = iconSync.beginMotionLock(theme: theme ?? iconSync.dockIconTheme)
        let rawSize = tileSize()
        let side = (rawSize.width > 0 && rawSize.height > 0) ? min(rawSize.width, rawSize.height) : 128.0
        let view = FlxDockTileView(
            frame: NSRect(x: 0, y: 0, width: side, height: side),
            dockIconTheme: lockedTheme,
            progress: 0.0,
            pixelSize: pixelSize
        )
        activeTileView = view
        activeLockedTheme = lockedTheme
        setContentView(view)
        displayTile()
        return view
    }

    public func stepMotion(progress: Double) {
        guard let view = activeTileView else { return }
        view.progress = max(0.0, min(1.0, progress))
        displayTile()
    }

    public func finishMotion(applyPendingAsync: Bool = true) {
        guard let lockedTheme = activeLockedTheme else { return }
        activeTileView?.progress = 1.0
        iconSync.ensureStaticIconBeforeTileClear(for: lockedTheme)
        activeTileView = nil
        activeLockedTheme = nil
        setContentView(nil)
        displayTile()
        if let pending = iconSync.finishMotionLock(), pending != lockedTheme, applyPendingAsync {
            let capturedGeneration = iconSync.syncGeneration
            let liveThemeResolver = self.resolveLiveTheme
            DispatchQueue.main.async { [weak iconSync = self.iconSync] in
                guard let iconSync, iconSync.syncGeneration == capturedGeneration else { return }
                let liveTheme = liveThemeResolver()
                _ = iconSync.sync(for: liveTheme, force: true)
            }
        }
    }

    public func handleMotionFrame(progress: Double, finished: Bool) {
        if finished {
            finishMotion()
        } else {
            stepMotion(progress: progress)
        }
    }

    @discardableResult
    public func playIfAllowed(for theme: SolidTheme? = nil, now: TimeInterval = ProcessInfo.processInfo.systemUptime) -> Bool {
        guard canTrigger(now: now), NSApp != nil else { return false }
        let targetTheme = theme ?? iconSync.dockIconTheme
        let started = FlxYoukunMotion.runOnce(slot: 0) { [weak self] p, finished in
            guard let self else { return }
            self.handleMotionFrame(progress: p, finished: finished)
        }
        guard started else { return false }
        _ = beginMotionSession(for: targetTheme, pixelSize: 256)
        return true
    }
}
