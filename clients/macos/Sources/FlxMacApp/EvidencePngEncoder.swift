// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Fast, lossless-for-UI-palettes 256-color median-cut indexed PNG encoder using native
/// CoreGraphics `CGColorSpace(indexedBaseSpace:...)` + ImageIO.
/// Preserves full 2x Retina pixel dimensions while keeping 6 UI screenshots well under 900 KB.
enum EvidencePngEncoder {
    private struct ColorBox {
        var entries: [(r: Int, g: Int, b: Int, count: Int)]
        var totalCount: Int

        var minR: Int { entries.map(\.r).min() ?? 0 }
        var maxR: Int { entries.map(\.r).max() ?? 0 }
        var minG: Int { entries.map(\.g).min() ?? 0 }
        var maxG: Int { entries.map(\.g).max() ?? 0 }
        var minB: Int { entries.map(\.b).min() ?? 0 }
        var maxB: Int { entries.map(\.b).max() ?? 0 }

        var widestRange: Int {
            max(maxR - minR, max(maxG - minG, maxB - minB))
        }

        func representativeColor() -> (UInt8, UInt8, UInt8) {
            var sumR = 0
            var sumG = 0
            var sumB = 0
            var total = 0
            for e in entries {
                sumR += e.r * e.count
                sumG += e.g * e.count
                sumB += e.b * e.count
                total += e.count
            }
            guard total > 0 else { return (0, 0, 0) }
            return (
                UInt8(min(255, (sumR + total / 2) / total)),
                UInt8(min(255, (sumG + total / 2) / total)),
                UInt8(min(255, (sumB + total / 2) / total))
            )
        }
    }

    static func writeIndexedPNG(cgImage: CGImage, to url: URL) throws {
        let width = cgImage.width
        let height = cgImage.height
        let pixelCount = width * height
        var rgba = [UInt8](repeating: 0, count: pixelCount * 4)

        let rgbSpace = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: &rgba,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: rgbSpace,
            bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue
        ) else {
            throw NSError(domain: "EvidencePngEncoder", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to create RGB context"])
        }
        ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))

        // Build 6-bit-per-channel exact histogram (64^3 = 262,144 buckets -> crisp UI edges & shadows)
        let bucketCount = 64 * 64 * 64
        var counts = [Int](repeating: 0, count: bucketCount)
        var sumR = [Int](repeating: 0, count: bucketCount)
        var sumG = [Int](repeating: 0, count: bucketCount)
        var sumB = [Int](repeating: 0, count: bucketCount)

        for i in 0..<pixelCount {
            let base = i * 4
            let r = Int(rgba[base])
            let g = Int(rgba[base + 1])
            let b = Int(rgba[base + 2])
            let key = ((r >> 2) << 12) | ((g >> 2) << 6) | (b >> 2)
            counts[key] += 1
            sumR[key] += r
            sumG[key] += g
            sumB[key] += b
        }

        var entries: [(r: Int, g: Int, b: Int, count: Int)] = []
        entries.reserveCapacity(4096)
        for key in 0..<bucketCount where counts[key] > 0 {
            let c = counts[key]
            entries.append((sumR[key] / c, sumG[key] / c, sumB[key] / c, c))
        }

        // Median-cut into up to 256 palette colors
        var boxes = [ColorBox(entries: entries, totalCount: pixelCount)]
        while boxes.count < 256 {
            guard let splitIdx = boxes.enumerated()
                .filter({ $0.element.entries.count > 1 && $0.element.widestRange > 0 })
                .max(by: {
                    ($0.element.widestRange * $0.element.totalCount) < ($1.element.widestRange * $1.element.totalCount)
                })?.offset else {
                break
            }
            let box = boxes.remove(at: splitIdx)
            let rangeR = box.maxR - box.minR
            let rangeG = box.maxG - box.minG
            let rangeB = box.maxB - box.minB
            let sorted: [(r: Int, g: Int, b: Int, count: Int)]
            if rangeR >= rangeG && rangeR >= rangeB {
                sorted = box.entries.sorted { $0.r < $1.r }
            } else if rangeG >= rangeB {
                sorted = box.entries.sorted { $0.g < $1.g }
            } else {
                sorted = box.entries.sorted { $0.b < $1.b }
            }

            let half = box.totalCount / 2
            var acc = 0
            var pivot = 1
            for idx in 0..<(sorted.count - 1) {
                acc += sorted[idx].count
                pivot = idx + 1
                if acc >= half { break }
            }
            let left = Array(sorted[0..<pivot])
            let right = Array(sorted[pivot..<sorted.count])
            let leftCount = left.reduce(0) { $0 + $1.count }
            boxes.append(ColorBox(entries: left, totalCount: leftCount))
            boxes.append(ColorBox(entries: right, totalCount: box.totalCount - leftCount))
        }

        let palette: [(UInt8, UInt8, UInt8)] = boxes.map { $0.representativeColor() }
        var colorTable = [UInt8]()
        colorTable.reserveCapacity(palette.count * 3)
        for (r, g, b) in palette {
            colorTable.append(r)
            colorTable.append(g)
            colorTable.append(b)
        }

        // Build O(1) 6-bit bucket -> nearest palette index LUT
        var lut = [UInt8](repeating: 0, count: bucketCount)
        for key in 0..<bucketCount where counts[key] > 0 {
            let c = counts[key]
            let r = sumR[key] / c
            let g = sumG[key] / c
            let b = sumB[key] / c
            var bestIdx: UInt8 = 0
            var bestDist = Int.max
            for (pIdx, col) in palette.enumerated() {
                let dr = r - Int(col.0)
                let dg = g - Int(col.1)
                let db = b - Int(col.2)
                let dist = dr * dr + dg * dg + db * db
                if dist < bestDist {
                    bestDist = dist
                    bestIdx = UInt8(pIdx)
                    if dist == 0 { break }
                }
            }
            lut[key] = bestIdx
        }

        var indexedPixels = [UInt8](repeating: 0, count: pixelCount)
        for i in 0..<pixelCount {
            let base = i * 4
            let key = ((Int(rgba[base]) >> 2) << 12)
                | ((Int(rgba[base + 1]) >> 2) << 6)
                | (Int(rgba[base + 2]) >> 2)
            indexedPixels[i] = lut[key]
        }

        guard let indexedSpace = colorTable.withUnsafeBufferPointer({ ptr -> CGColorSpace? in
            guard let base = ptr.baseAddress else { return nil }
            return CGColorSpace(indexedBaseSpace: rgbSpace, last: palette.count - 1, colorTable: base)
        }) else {
            throw NSError(domain: "EvidencePngEncoder", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to create indexed color space"])
        }

        let data = Data(indexedPixels)
        guard let provider = CGDataProvider(data: data as CFData),
              let outImage = CGImage(
                  width: width,
                  height: height,
                  bitsPerComponent: 8,
                  bitsPerPixel: 8,
                  bytesPerRow: width,
                  space: indexedSpace,
                  bitmapInfo: CGBitmapInfo(rawValue: 0),
                  provider: provider,
                  decode: nil,
                  shouldInterpolate: false,
                  intent: .defaultIntent
              ) else {
            throw NSError(domain: "EvidencePngEncoder", code: 3, userInfo: [NSLocalizedDescriptionKey: "Failed to build indexed CGImage"])
        }

        guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
            throw NSError(domain: "EvidencePngEncoder", code: 4, userInfo: [NSLocalizedDescriptionKey: "Failed to open PNG destination"])
        }
        CGImageDestinationAddImage(dest, outImage, nil)
        guard CGImageDestinationFinalize(dest) else {
            throw NSError(domain: "EvidencePngEncoder", code: 5, userInfo: [NSLocalizedDescriptionKey: "Failed to finalize indexed PNG"])
        }
    }
}
#endif
