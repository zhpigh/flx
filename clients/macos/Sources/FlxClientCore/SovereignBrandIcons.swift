// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreGraphics
import FlxCopyBlob
import Foundation

/// Verbatim official third-party monochrome brand vector renderer (`@lobehub/icons-static-svg@1.107.0`, MIT).
/// Decodes the compressed `24x24` vector table from `FlxCopyBlob` lazily once and renders crisp 2x
/// CoreGraphics images tinted to Strategy B monochrome ink (`#141414` light / `#EFEFEF` dark),
/// preserving `evenOdd` fill rules and sub-path `fill-opacity` (e.g. `doubao`).
public enum SovereignBrandIcons {
    private static let rawBlob: [UInt8] = {
        let len = flx_brand_icons_lzma_len()
        guard len > 0 else { return [] }
        let compressed = Data(bytes: flx_brand_icons_lzma_ptr(), count: len)
        guard let raw = BoundedLzma.decompress(compressed, maxOutputBytes: 64 * 1024) else { return [] }
        return [UInt8](raw)
    }()

    private static let offsets: [String: Int] = parseIndex(from: rawBlob)

    @inline(never)
    private static func opOperandBytes(_ op: UInt8) -> Int {
        op <= 1 ? 2 : (op == 2 ? 4 : (op == 3 ? 6 : (op == 4 ? 0 : -1)))
    }

    internal static func parseIndex(from b: [UInt8]) -> [String: Int] {
        guard b.count >= 2 else { return [:] }
        let count = Int(b[0]) | (Int(b[1]) << 8)
        var pos = 2
        var map: [String: Int] = [:]
        for _ in 0..<count {
            guard pos + 2 <= b.count else { return [:] }
            let idLen = Int(b[pos]); let pathCount = Int(b[pos + 1]); pos += 2
            guard idLen > 0, pos + idLen <= b.count else { return [:] }
            let id = String(decoding: b[pos..<(pos + idLen)], as: UTF8.self)
            pos += idLen
            let start = pos
            for _ in 0..<pathCount {
                guard pos + 4 <= b.count else { return [:] }
                let opCount = Int(b[pos + 2]) | (Int(b[pos + 3]) << 8); pos += 4
                for _ in 0..<opCount {
                    guard pos + 1 <= b.count else { return [:] }
                    let need = opOperandBytes(b[pos]); pos += 1
                    guard need >= 0, pos + need <= b.count else { return [:] }
                    pos += need
                }
            }
            map[id] = (start << 8) | pathCount
        }
        return map
    }

    private static let cacheLock = NSLock()
    private static var imageCache: [String: NSImage] = [:]

    public static var brandIds: Set<String> { Set(offsets.keys) }
    public static func hasIcon(for brandId: String) -> Bool { offsets[brandId.lowercased()] != nil }

    /// Renders a crisp 2x monochrome `NSImage` for `brandId`, or `nil` for unknown/custom brands.
    @inline(never)
    public static func makeImage(brandId: String, size: CGFloat = 18, isDark: Bool) -> NSImage? {
        let key = brandId.lowercased()
        guard let entry = offsets[key] else { return nil }
        let pxSize = max(8, Int(round(size * 2.0)))
        let cacheKey = "\(key):\(pxSize):\(isDark ? 1 : 0)"
        if let hit = cacheLock.withLock({ imageCache[cacheKey] }) { return hit }
        guard let img = renderImage(from: rawBlob, start: entry >> 8, pathCount: entry & 0xFF, size: size, isDark: isDark) else { return nil }
        cacheLock.withLock { imageCache[cacheKey] = img }
        return img
    }

    @inline(never)
    internal static func renderImage(from b: [UInt8], start: Int, pathCount: Int, size: CGFloat = 18, isDark: Bool) -> NSImage? {
        guard start >= 0, pathCount >= 0, start <= b.count else { return nil }
        let pxSize = max(8, Int(round(size * 2.0)))
        let space = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: nil, width: pxSize, height: pxSize, bitsPerComponent: 8, bytesPerRow: pxSize * 4,
            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else { return nil }

        ctx.setAllowsAntialiasing(true)
        ctx.setShouldAntialias(true)
        let s = CGFloat(pxSize)
        ctx.translateBy(x: 0, y: s)
        ctx.scaleBy(x: s / 24.0, y: -s / 24.0)

        let ink: CGFloat = isDark ? (239.0 / 255.0) : (20.0 / 255.0)
        var pos = start
        func pt() -> CGPoint {
            let x = (CGFloat(b[pos]) / 9.0) - 2.0
            let y = (CGFloat(b[pos + 1]) / 9.0) - 2.0
            pos += 2
            return CGPoint(x: x, y: y)
        }
        for _ in 0..<pathCount {
            guard pos + 4 <= b.count else { return nil }
            let eo = b[pos] != 0
            let alpha = CGFloat(b[pos + 1]) / 255.0
            let opCount = Int(b[pos + 2]) | (Int(b[pos + 3]) << 8)
            pos += 4
            let path = CGMutablePath()
            for _ in 0..<opCount {
                guard pos + 1 <= b.count else { return nil }
                let op = b[pos]; pos += 1
                let need = opOperandBytes(op)
                guard need >= 0, pos + need <= b.count else { return nil }
                if op == 0 { path.move(to: pt()) }
                else if op == 1 { path.addLine(to: pt()) }
                else if op == 2 { let c = pt(); path.addQuadCurve(to: pt(), control: c) }
                else if op == 3 { let c1 = pt(); let c2 = pt(); path.addCurve(to: pt(), control1: c1, control2: c2) }
                else { path.closeSubpath() }
            }
            ctx.addPath(path)
            ctx.setFillColor(red: ink, green: ink, blue: ink, alpha: alpha)
            ctx.fillPath(using: eo ? .evenOdd : .winding)
        }

        guard let cgImage = ctx.makeImage() else { return nil }
        let rep = NSBitmapImageRep(cgImage: cgImage)
        rep.size = NSSize(width: size, height: size)
        let img = NSImage(size: NSSize(width: size, height: size))
        img.addRepresentation(rep)
        return img
    }
}
