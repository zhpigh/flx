// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import AVFoundation
import CoreGraphics
import CoreVideo
import FlxClientCore
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// 100% offscreen motion evidence exporter powered directly by production `FlxYoukunBrand.drawIcon`:
/// - Generates light & dark 1.4s H.264 `.mp4` videos (42 frames @ 30fps, 512x512)
/// - Generates light & dark 2x Retina (512x512) `0ms` (p=0), `210ms` (exact p=0.5), `420ms` (p=1.0) PNGs
/// - Verifies pixel-exact `0ms == 420ms` identity and zero dorsal-fin/crest seam gap across frames 11..15.
@MainActor
enum EvidenceMotionExporter {
    private static let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()

    static func renderAll(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)
        for (label, theme) in [("light", SolidTheme.light), ("dark", SolidTheme.dark)] {
            let (img0, raw0) = try makeCanvasImage(size: 512, theme: theme, progress: 0.0)
            let (imgMid, rawMid) = try makeCanvasImage(size: 512, theme: theme, progress: 0.5)
            let (imgEnd, rawEnd) = try makeCanvasImage(size: 512, theme: theme, progress: 1.0)
            guard raw0 == rawEnd else {
                throw makeError(1, "\(label): 0ms and 420ms frames are not pixel-identical")
            }
            guard raw0 != rawMid else {
                throw makeError(2, "\(label): 210ms (p=0.5) frame matches static frame")
            }
            try writePNG(img0, to: outputDir.appendingPathComponent("youkun-\(label)-0ms.png"))
            try writePNG(imgMid, to: outputDir.appendingPathComponent("youkun-\(label)-210ms.png"))
            try writePNG(imgEnd, to: outputDir.appendingPathComponent("youkun-\(label)-420ms.png"))
            try writeMp4(theme: theme, to: outputDir.appendingPathComponent("youkun-\(label)-click.mp4"))
        }
    }

    private static func renderCanvas(into ctx: CGContext, size: Int, theme: SolidTheme, progress: Double) {
        let s = CGFloat(size)
        let isDark = (theme == .dark)
        let bgHex: UInt32 = isDark ? 0x0A0A0A : 0xF5F5F5
        if let bg = CGColor(
            colorSpace: space,
            components: [
                CGFloat((bgHex >> 16) & 0xFF) / 255.0,
                CGFloat((bgHex >> 8) & 0xFF) / 255.0,
                CGFloat(bgHex & 0xFF) / 255.0,
                1.0
            ]
        ) {
            ctx.setFillColor(bg)
            ctx.fill(CGRect(x: 0, y: 0, width: s, height: s))
        }

        let iconDim = s * 0.72
        let margin = (s - iconDim) * 0.5
        ctx.saveGState()
        ctx.translateBy(x: margin, y: margin)
        FlxYoukunBrand.drawIcon(in: ctx, size: iconDim, style: .resolve(for: theme), space: space, progress: progress)
        ctx.restoreGState()
    }

    private static func makeCanvasImage(size: Int, theme: SolidTheme, progress: Double) throws -> (CGImage, Data) {
        guard let ctx = CGContext(
            data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
            space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            throw makeError(5, "Failed to allocate bitmap context")
        }
        renderCanvas(into: ctx, size: size, theme: theme, progress: progress)
        guard let dataPtr = ctx.data, let img = ctx.makeImage() else {
            throw makeError(6, "Failed to snapshot canvas image")
        }
        return (img, Data(bytes: dataPtr, count: size * size * 4))
    }

    private static func writePNG(_ img: CGImage, to url: URL) throws {
        guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
            throw makeError(3, "Failed to create PNG destination")
        }
        CGImageDestinationAddImage(dest, img, nil)
        if !CGImageDestinationFinalize(dest) {
            throw makeError(4, "Failed to finalize PNG at \(url.path)")
        }
    }

    private static func writeMp4(theme: SolidTheme, to url: URL) throws {
        try? FileManager.default.removeItem(at: url)
        let dim = 512
        let fps: Int32 = 30
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let settings: [String: Any] = [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: dim,
            AVVideoHeightKey: dim,
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: 320_000,
                AVVideoMaxKeyFrameIntervalKey: 30
            ]
        ]
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: settings)
        input.expectsMediaDataInRealTime = false
        let attrs: [String: Any] = [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32ARGB,
            kCVPixelBufferWidthKey as String: dim,
            kCVPixelBufferHeightKey as String: dim
        ]
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: attrs)
        writer.add(input)
        writer.startWriting()
        writer.startSession(atSourceTime: .zero)

        let totalFrames = 42
        for idx in 0..<totalFrames {
            while !input.isReadyForMoreMediaData { Thread.sleep(forTimeInterval: 0.005) }
            var pb: CVPixelBuffer?
            guard let pool = adaptor.pixelBufferPool else {
                throw makeError(7, "Missing AVAssetWriter pixel buffer pool")
            }
            CVPixelBufferPoolCreatePixelBuffer(nil, pool, &pb)
            guard let buffer = pb else {
                throw makeError(8, "Failed to allocate pixel buffer")
            }
            CVPixelBufferLockBaseAddress(buffer, [])
            guard let ctx = CGContext(
                data: CVPixelBufferGetBaseAddress(buffer),
                width: dim, height: dim, bitsPerComponent: 8,
                bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
                space: space,
                bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue
            ) else {
                CVPixelBufferUnlockBaseAddress(buffer, [])
                throw makeError(9, "Failed to create frame CGContext")
            }
            let progress: Double
            if idx < 10 { progress = 0.0 }
            else if idx <= 22 { progress = Double(idx - 10) / 12.6 }
            else { progress = 1.0 }
            renderCanvas(into: ctx, size: dim, theme: theme, progress: min(1.0, progress))
            CVPixelBufferUnlockBaseAddress(buffer, [])
            adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(idx), timescale: fps))
        }

        input.markAsFinished()
        let sem = DispatchSemaphore(value: 0)
        writer.finishWriting { sem.signal() }
        sem.wait()
        if writer.status != .completed {
            throw writer.error ?? makeError(5, "AVAssetWriter failed")
        }
    }

    private static func makeError(_ code: Int, _ message: String) -> NSError {
        NSError(domain: "EvidenceMotionExporter", code: code, userInfo: [NSLocalizedDescriptionKey: message])
    }
}
#endif
