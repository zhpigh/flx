// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreGraphics
import Foundation

/// Exact SSOT §5 Youkun 420ms "Breakwater Glide" keyframe pose on the canonical 512x512 grid.
public struct FlxYoukunMotionPose: Equatable, Sendable {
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
    @MainActor
    @inline(never)
    public static func runOnce(slot: Int, onFrame: @escaping @MainActor (Double) -> Void) {
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else { return }
        let start = ProcessInfo.processInfo.systemUptime
        let prev = slot == 0 ? lastDockTrigger : (slot == 1 ? lastBrandTrigger : lastMenuTrigger)
        guard (start - prev) >= throttleSeconds else { return }
        if slot == 0 { lastDockTrigger = start }
        else if slot == 1 { lastBrandTrigger = start }
        else { lastMenuTrigger = start }
        Timer.scheduledTimer(withTimeInterval: 1.0 / 30.0, repeats: true) { timer in
            MainActor.assumeIsolated {
                let p = (ProcessInfo.processInfo.systemUptime - start) / durationSeconds
                if p >= 1.0 {
                    timer.invalidate()
                    onFrame(0.0)
                } else {
                    onFrame(p)
                }
            }
        }
    }
}

/// Single-shot 420ms Dock tile micro-motion driver (30fps, 1.2s throttle, Reduce Motion safe, 0% idle CPU).
@MainActor
public final class FlxDockMotionPlayer {
    public static let shared = FlxDockMotionPlayer()

    private var tileView: NSImageView?

    public func canTrigger(
        now: TimeInterval = ProcessInfo.processInfo.systemUptime,
        reduceMotion: Bool = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    ) -> Bool {
        !reduceMotion && (now - FlxYoukunMotion.lastDockTrigger) >= FlxYoukunMotion.throttleSeconds
    }

    @discardableResult
    public func playIfAllowed(for theme: SolidTheme, now: TimeInterval = ProcessInfo.processInfo.systemUptime) -> Bool {
        guard canTrigger(now: now), let app = NSApp else { return false }
        let view = NSImageView(frame: NSRect(x: 0, y: 0, width: 128, height: 128))
        view.image = FlxYoukunBrand.makeApplicationIconImage(for: theme, pixelSize: 256)
        tileView = view
        app.dockTile.contentView = view
        app.dockTile.display()
        FlxYoukunMotion.runOnce(slot: 0) { [weak self] p in
            guard let self else { return }
            if p <= 0.0 {
                self.tileView = nil
                NSApp?.dockTile.contentView = nil
            } else {
                self.tileView?.image = FlxYoukunBrand.makeAnimatedApplicationIconImage(for: theme, pixelSize: 256, progress: p)
            }
            NSApp?.dockTile.display()
        }
        return true
    }
}
