// SPDX-License-Identifier: Apache-2.0

import CoreGraphics
import CoreImage
import Foundation
import ImageIO
import Vision

/// Native macOS QR code decoder & generator built strictly on Apple `Vision` (`VNDetectBarcodesRequest`),
/// `ImageIO` (PNG/JPG/HEIC/WebP), and `CoreImage` — zero third-party dependencies.
public enum QrCodeDecoder {
    public enum DecodeError: Error, Equatable, Sendable {
        case invalidImageData
        case noQrCodeFound
        case visionFailure(String)
    }

    /// Decode the first non-empty QR code payload from a `CGImage`.
    public static func decode(cgImage: CGImage) throws -> String {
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

    /// Decode a QR code from raw PNG, JPEG, HEIC, TIFF, or WebP image bytes.
    public static func decode(imageData: Data) throws -> String {
        guard !imageData.isEmpty,
              let source = CGImageSourceCreateWithData(imageData as CFData, nil),
              let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            throw DecodeError.invalidImageData
        }
        return try decode(cgImage: cgImage)
    }

    /// Decode a QR code from a local image file URL (PNG, JPEG, HEIC, WebP, TIFF).
    public static func decode(fileURL: URL) throws -> String {
        let data: Data
        do {
            data = try Data(contentsOf: fileURL)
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
