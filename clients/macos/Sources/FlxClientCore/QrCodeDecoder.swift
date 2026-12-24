// SPDX-License-Identifier: Apache-2.0

import CoreGraphics
import CoreImage
import Foundation
import ImageIO
import Vision

/// Native macOS QR code decoder & generator built strictly on Apple `Vision` (`VNDetectBarcodesRequest`),
/// `ImageIO` (PNG/JPG/HEIC/WebP), and `CoreImage` — zero third-party dependencies.
public enum QrCodeDecoder {
    /// Hard safety ceiling on input image file/buffer size (16 MiB) to prevent OOM.
    public static let maxImageFileBytes: Int = 16 * 1024 * 1024
    /// Hard safety ceiling on image width/height before pixel decode (4096 × 4096) to prevent decompression bombs.
    public static let maxImagePixelDimension: Int = 4096
    /// Maximum pixel dimension decoded into memory for Vision QR detection.
    public static let decodeThumbnailMaxPixelSize: Int = 2048

    public enum DecodeError: Error, Equatable, Sendable {
        case invalidImageData
        case imageTooLarge
        case unsupportedFormat
        case noQrCodeFound
        case visionFailure(String)
    }

    /// Decode the first non-empty QR code payload from a `CGImage`.
    public static func decode(cgImage: CGImage) throws -> String {
        guard cgImage.width > 0, cgImage.height > 0 else {
            throw DecodeError.invalidImageData
        }
        guard cgImage.width <= maxImagePixelDimension, cgImage.height <= maxImagePixelDimension else {
            throw DecodeError.imageTooLarge
        }
        let request = VNDetectBarcodesRequest()
        request.symbologies = [.qr]
        let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
        do {
            try handler.perform([request])
        } catch {
            throw DecodeError.visionFailure(error.localizedDescription)
        }
        let observations = request.results ?? []
        for observation in observations {
            if let payload = observation.payloadStringValue?
                .trimmingCharacters(in: .whitespacesAndNewlines),
               !payload.isEmpty {
                return payload
            }
        }
        throw DecodeError.noQrCodeFound
    }

    /// Decode a QR code from raw PNG, JPEG, HEIC, TIFF, or WebP image bytes with strict
    /// size and pre-decode pixel dimension guards (`<= 16 MiB`, `<= 4096 × 4096`).
    public static func decode(imageData: Data) throws -> String {
        guard !imageData.isEmpty else {
            throw DecodeError.invalidImageData
        }
        guard imageData.count <= maxImageFileBytes else {
            throw DecodeError.imageTooLarge
        }
        let sourceOptions: [CFString: Any] = [kCGImageSourceShouldCache: false]
        guard let source = CGImageSourceCreateWithData(imageData as CFData, sourceOptions as CFDictionary) else {
            throw DecodeError.invalidImageData
        }
        guard let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let pixelWidth = (props[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue,
              let pixelHeight = (props[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue,
              pixelWidth > 0,
              pixelHeight > 0 else {
            throw DecodeError.invalidImageData
        }
        guard pixelWidth <= maxImagePixelDimension, pixelHeight <= maxImagePixelDimension else {
            throw DecodeError.imageTooLarge
        }
        let maxSide = min(max(pixelWidth, pixelHeight), decodeThumbnailMaxPixelSize)
        let thumbOptions: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: false,
            kCGImageSourceThumbnailMaxPixelSize: maxSide
        ]
        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary) else {
            throw DecodeError.invalidImageData
        }
        return try decode(cgImage: cgImage)
    }

    /// Decode a QR code from a local image file URL (PNG, JPEG, HEIC, WebP, TIFF) after
    /// verifying it is a regular file within the 16 MiB size cap before reading bytes.
    public static func decode(fileURL: URL) throws -> String {
        guard fileURL.isFileURL else {
            throw DecodeError.unsupportedFormat
        }
        let values: URLResourceValues
        do {
            values = try fileURL.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey])
        } catch {
            throw DecodeError.invalidImageData
        }
        guard values.isRegularFile == true else {
            throw DecodeError.unsupportedFormat
        }
        if let fileSize = values.fileSize, fileSize > maxImageFileBytes {
            throw DecodeError.imageTooLarge
        }
        let data: Data
        do {
            data = try Data(contentsOf: fileURL, options: [.mappedIfSafe])
        } catch {
            throw DecodeError.invalidImageData
        }
        return try decode(imageData: data)
    }

    /// Generate a crisp black-on-white QR `CGImage` for deterministic testing and previews.
    public static func generateQrCGImage(from text: String, scale: CGFloat = 8.0) -> CGImage? {
        guard let data = text.data(using: .utf8),
              let filter = CIFilter(name: "CIQRCodeGenerator") else {
            return nil
        }
        filter.setValue(data, forKey: "inputMessage")
        filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        let padded = scaled.extent.insetBy(dx: -scale * 4, dy: -scale * 4)
        let bg = CIImage(color: CIColor.white).cropped(to: padded)
        let composited = scaled.composited(over: bg)
        let context = CIContext(options: [.useSoftwareRenderer: false])
        return context.createCGImage(composited, from: padded)
    }
}
