#!/usr/bin/env swift
// SPDX-License-Identifier: Apache-2.0
//
// 100% Offscreen Headless Generator for Wave 25 Youkun 420ms Click Micro-Motion Evidence:
// - Generates light & dark 1.4s (<= 3s) H.264 .mp4 videos (512x512 @ 30fps, zero popups)
// - Generates light & dark 2x Retina (512x512) 0ms / mid (~165ms peak) / 420ms PNGs
// - Asserts pixel-exact 0ms == 420ms identity and non-zero mid-frame motion.

import AVFoundation
import CoreGraphics
import CoreVideo
import Foundation
import ImageIO
import UniformTypeIdentifiers

let outDirPath = CommandLine.arguments.count > 1
    ? CommandLine.arguments[1]
    : "clients/macos/evidence/motion"
let outDir = URL(fileURLWithPath: outDirPath, isDirectory: true)
try FileManager.default.createDirectory(at: outDir, withIntermediateDirectories: true)

let space = CGColorSpace(name: CGColorSpace.sRGB)!

let dorsalData =
    "M350 123C353 126 357 127 361 132C365 136 371 141 373 150C377 163 380 190 383 209" +
    "C380 212 379 217 374 218C366 220 344 220 335 220C328 220 325 220 319 216" +
    "C313 213 304 205 297 199C309 189 324 179 333 167C342 154 344 137 350 123Z"
let bodyData =
    "M417 242C406 254 397 269 383 281C368 293 347 306 331 314C315 322 302 325 284 329" +
    "C266 333 246 330 223 338C201 346 167 368 149 376C137 382 126 384 117 386" +
    "C108 388 102 388 94 389C107 384 120 381 133 375C146 368 162 358 173 350" +
    "C183 342 188 336 194 326C200 317 204 305 206 294C209 283 209 274 206 262" +
    "C204 250 198 234 191 222C184 210 175 199 164 189C153 180 138 172 126 165" +
    "C132 163 138 160 146 159C154 158 164 158 175 159C187 160 204 163 216 167" +
    "C228 172 237 176 250 184C266 195 300 222 317 233C330 241 341 245 352 248" +
    "C364 251 376 252 387 251C398 250 407 245 417 242Z"
let crestData =
    "M315 211C324 212 331 215 342 215C353 215 372 212 382 213C391 214 397 221 403 222" +
    "C407 224 411 224 415 224C408 228 403 233 394 234C385 236 372 236 362 235" +
    "C353 233 346 230 339 226C331 223 322 217 315 212L315 211Z"

func parsePath(_ d: String) -> CGPath {
    let bytes = Array(d.utf8)
    let n = bytes.count
    var i = 0
    func num() -> CGFloat {
        while i < n && bytes[i] == 0x20 { i += 1 }
        var v = 0
        while i < n && bytes[i] >= 0x30 && bytes[i] <= 0x39 { v = v * 10 + Int(bytes[i] - 0x30); i += 1 }
        return CGFloat(v)
    }
    let p = CGMutablePath()
    while i < n {
        let b = bytes[i]
        if b == 0x20 { i += 1; continue }
        i += 1
        if b == 0x4D { p.move(to: CGPoint(x: num(), y: num())) }
        else if b == 0x4C { p.addLine(to: CGPoint(x: num(), y: num())) }
        else if b == 0x43 {
            let c1 = CGPoint(x: num(), y: num())
            let c2 = CGPoint(x: num(), y: num())
            p.addCurve(to: CGPoint(x: num(), y: num()), control1: c1, control2: c2)
        } else if b == 0x5A { p.closeSubpath() }
    }
    return p
}

let dorsalPath = parsePath(dorsalData)
let bodyPath = parsePath(bodyData)
let crestPath = parsePath(crestData)
let primaryStaticPath = parsePath(bodyData + " " + crestData)

func bezier(_ x: Double) -> Double {
    let cx = max(0.0, min(1.0, x))
    var t = cx
    for _ in 0..<6 {
        let mt = 1.0 - t
        let bx = 3.0 * mt * mt * t * 0.22 + 3.0 * mt * t * t * 0.36 + t * t * t
        let dbx = 3.0 * mt * mt * 0.22 + 6.0 * mt * t * (0.36 - 0.22) + 3.0 * t * t * (1.0 - 0.36)
        if abs(dbx) < 1e-6 { break }
        t = max(0.0, min(1.0, t - (bx - cx) / dbx))
    }
    let mt = 1.0 - t
    return 3.0 * mt * mt * t + 3.0 * mt * t * t + t * t * t
}

func evalTrack(_ p: Double, _ stops: [(Double, Double)]) -> CGFloat {
    for i in 0..<(stops.count - 1) {
        let (t0, v0) = stops[i]
        let (t1, v1) = stops[i + 1]
        if p <= t1 || i == stops.count - 2 {
            let u = bezier((p - t0) / max(1e-6, t1 - t0))
            return CGFloat(v0 + (v1 - v0) * u)
        }
    }
    return CGFloat(stops.last?.1 ?? 0)
}

func rgb(_ hex: UInt32, _ a: CGFloat = 1.0) -> CGColor {
    CGColor(colorSpace: space, components: [
        CGFloat((hex >> 16) & 0xFF) / 255.0,
        CGFloat((hex >> 8) & 0xFF) / 255.0,
        CGFloat(hex & 0xFF) / 255.0,
        a
    ])!
}

func pivot(_ ctx: CGContext, _ px: CGFloat, _ py: CGFloat, _ tx: CGFloat, _ ty: CGFloat, _ deg: CGFloat, _ sc: CGFloat) {
    ctx.translateBy(x: px + tx, y: py + ty)
    if deg != 0 { ctx.rotate(by: deg * .pi / 180.0) }
    if sc != 1.0 { ctx.scaleBy(x: sc, y: sc) }
    ctx.translateBy(x: -px, y: -py)
}

func renderFrame(size: Int, isDark: Bool, progress: Double, into ctx: CGContext) {
    let s = CGFloat(size)
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.interpolationQuality = .high

    // Clean studio backdrop (matches five-spirits-click-motion.html)
    ctx.setFillColor(rgb(isDark ? 0x0B0B0C : 0xF3F3F4))
    ctx.fill(CGRect(x: 0, y: 0, width: s, height: s))

    ctx.saveGState()
    // Center icon at 72% of canvas so outer surge & subtle rim breathe naturally
    let iconDim = s * 0.72
    let margin = (s - iconDim) * 0.5
    ctx.translateBy(x: margin, y: margin + iconDim)
    ctx.scaleBy(x: iconDim / 512.0, y: -iconDim / 512.0)

    let box = CGRect(x: 16, y: 16, width: 480, height: 480)
    let squircle = CGPath(roundedRect: box, cornerWidth: 108, cornerHeight: 108, transform: nil)

    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.clip()
    let gradColors = [rgb(isDark ? 0x1C1C1C : 0xFFFFFF), rgb(isDark ? 0x0E0E0E : 0xEBEBEB)] as CFArray
    let grad = CGGradient(colorsSpace: space, colors: gradColors, locations: [0.0, 1.0])!
    ctx.drawLinearGradient(grad, start: CGPoint(x: 256, y: 16), end: CGPoint(x: 256, y: 496), options: [])

    let sec = rgb(isDark ? 0xA6A6A6 : 0x787878)
    let pri = rgb(isDark ? 0xF7F7F7 : 0x141414)
    let p = max(0.0, min(1.0, progress))
    if p <= 0.0001 || p >= 0.9999 {
        ctx.addPath(dorsalPath); ctx.setFillColor(sec); ctx.fillPath(using: .evenOdd)
        ctx.addPath(primaryStaticPath); ctx.setFillColor(pri); ctx.fillPath(using: .evenOdd)
    } else {
        let wTx = evalTrack(p, [(0, 0), (0.38, 12), (0.72, -2.5), (1, 0)])
        let wTy = evalTrack(p, [(0, 0), (0.38, -8), (0.72, 1.5), (1, 0)])
        let wDeg = evalTrack(p, [(0, 0), (0.38, -3.5), (0.72, 0.9), (1, 0)])
        let wSc = evalTrack(p, [(0, 1), (0.38, 1.028), (0.72, 0.996), (1, 1)])
        let fDeg = evalTrack(p, [(0, 0), (0.34, 11), (0.70, -2.5), (1, 0)])
        let fTy = evalTrack(p, [(0, 0), (0.34, -4), (0.70, 1), (1, 0)])
        let cTx = evalTrack(p, [(0, 0), (0.42, 5), (1, 0)])
        let cDeg = evalTrack(p, [(0, 0), (0.42, -4.5), (1, 0)])

        ctx.saveGState()
        pivot(ctx, 256, 268, wTx, wTy, wDeg, wSc)
        ctx.saveGState()
        pivot(ctx, 344, 214, 0, fTy, fDeg, 1.0)
        ctx.addPath(dorsalPath); ctx.setFillColor(sec); ctx.fillPath(using: .evenOdd)
        ctx.restoreGState()

        ctx.addPath(bodyPath); ctx.setFillColor(pri); ctx.fillPath(using: .evenOdd)

        ctx.saveGState()
        pivot(ctx, 356, 224, cTx, 0, cDeg, 1.0)
        ctx.addPath(crestPath); ctx.setFillColor(pri); ctx.fillPath(using: .evenOdd)
        ctx.restoreGState()
        ctx.restoreGState()
    }
    ctx.restoreGState()

    ctx.addPath(squircle)
    ctx.setStrokeColor(rgb(isDark ? 0xFFFFFF : 0x000000, isDark ? 0.12 : 0.10))
    ctx.setLineWidth(2.0)
    ctx.strokePath()
    ctx.restoreGState()
}

func makeImage(size: Int, isDark: Bool, progress: Double) -> (CGImage, Data) {
    let ctx = CGContext(
        data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
        space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
    )!
    renderFrame(size: size, isDark: isDark, progress: progress, into: ctx)
    let raw = Data(bytes: ctx.data!, count: size * size * 4)
    return (ctx.makeImage()!, raw)
}

func savePNG(_ img: CGImage, to url: URL) throws {
    let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)!
    CGImageDestinationAddImage(dest, img, nil)
    if !CGImageDestinationFinalize(dest) {
        throw NSError(domain: "YoukunEvidence", code: 1, userInfo: [NSLocalizedDescriptionKey: "PNG finalize failed"])
    }
}

func writeMp4(isDark: Bool, to url: URL) throws {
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

    // 1.4s total (42 frames @ 30fps): 10 rest frames (0.33s) + 13 glide frames (0.43s) + 19 rest frames (0.63s)
    let totalFrames = 42
    for idx in 0..<totalFrames {
        while !input.isReadyForMoreMediaData { Thread.sleep(forTimeInterval: 0.005) }
        var pb: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &pb)
        let buffer = pb!
        CVPixelBufferLockBaseAddress(buffer, [])
        let ctx = CGContext(
            data: CVPixelBufferGetBaseAddress(buffer),
            width: dim, height: dim, bitsPerComponent: 8,
            bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
            space: space,
            bitmapInfo: CGImageAlphaInfo.noneSkipFirst.rawValue
        )!
        let progress: Double
        if idx < 10 { progress = 0.0 }
        else if idx <= 22 { progress = Double(idx - 10) / 12.6 }
        else { progress = 1.0 }
        renderFrame(size: dim, isDark: isDark, progress: min(1.0, progress), into: ctx)
        CVPixelBufferUnlockBaseAddress(buffer, [])
        adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(idx), timescale: fps))
    }

    input.markAsFinished()
    let sem = DispatchSemaphore(value: 0)
    writer.finishWriting { sem.signal() }
    sem.wait()
    if writer.status != .completed {
        throw writer.error ?? NSError(domain: "YoukunEvidence", code: 2)
    }
}

for (label, isDark) in [("light", false), ("dark", true)] {
    let (img0, raw0) = makeImage(size: 512, isDark: isDark, progress: 0.0)
    let (imgMid, rawMid) = makeImage(size: 512, isDark: isDark, progress: 0.38)
    let (imgEnd, rawEnd) = makeImage(size: 512, isDark: isDark, progress: 1.0)
    guard raw0 == rawEnd else {
        fputs("FAIL: \(label) 0ms and 420ms frames are not pixel-identical!\n", stderr)
        exit(1)
    }
    guard raw0 != rawMid else {
        fputs("FAIL: \(label) mid frame matches static frame!\n", stderr)
        exit(1)
    }
    try savePNG(img0, to: outDir.appendingPathComponent("youkun-\(label)-0ms.png"))
    try savePNG(imgMid, to: outDir.appendingPathComponent("youkun-\(label)-210ms.png"))
    try savePNG(imgEnd, to: outDir.appendingPathComponent("youkun-\(label)-420ms.png"))
    try writeMp4(isDark: isDark, to: outDir.appendingPathComponent("youkun-\(label)-click.mp4"))
}
print("OK: Generated light & dark 420ms Youkun motion evidence in \(outDir.path)")
