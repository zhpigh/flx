// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

/// Minimal QR pairing modal:
/// - Clean CoreImage QR code + one plain human sentence + Copy Pairing Code button
/// - Strictly upholds L-014: plaintext URI stays in memory only, never enters `lastEnvelope`,
///   and clipboard writes attach `TransientType` + `ConcealedType` markers.
/// - Zero cryptographic fingerprints or technical jargon shown in UI.
struct PairDeviceSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette
    let onDismiss: () -> Void

    private static let transientPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
    private static let concealedPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")

    var body: some View {
        VStack(spacing: 16) {
            HStack {
                Text(localeStore.ui("pair.modal_title"))
                    .font(.system(size: 15.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                Spacer()
                Button {
                    onDismiss()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .frame(width: 26, height: 26)
                        .background(Circle().fill(palette.bgSubtle.swiftUIColor))
                }
                .buttonStyle(.plain)
            }

            if let session = viewModel.activePairSession {
                if let qrImage = CoreImageQrGenerator.render(payload: session.uri) {
                    Image(nsImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 176, height: 176)
                        .padding(12)
                        .background(
                            RoundedRectangle(cornerRadius: 12)
                                .fill(Color.white)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 12)
                                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
                        )
                }

                VStack(spacing: 4) {
                    Text(localeStore.ui("pair.scan_hint"))
                        .font(.system(size: 13.5, weight: .medium))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .multilineTextAlignment(.center)

                    let remSecs = viewModel.remainingPairSeconds(for: session)
                    Text(localeStore.ui("pair.expires_in", params: ["secs": "\(remSecs)"]))
                        .font(.system(size: 12))
                        .monospacedDigit()
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                }

                VStack(spacing: 8) {
                    Button {
                        copyEphemeralPairUri(session.uri)
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: viewModel.pairCopied ? "checkmark" : "doc.on.doc")
                                .font(.system(size: 12.5, weight: .semibold))
                            Text(localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy"))
                                .font(.system(size: 13, weight: .semibold))
                        }
                        .foregroundStyle(palette.accentContrast.swiftUIColor)
                        .frame(maxWidth: .infinity)
                        .frame(height: 36)
                        .background(
                            RoundedRectangle(cornerRadius: 9)
                                .fill(palette.accent.swiftUIColor)
                        )
                    }
                    .buttonStyle(.plain)

                    Button(localeStore.ui("pair.done")) {
                        onDismiss()
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .frame(maxWidth: .infinity)
                    .frame(height: 32)
                }
            } else if let err = viewModel.pairError {
                Text(err)
                    .font(.system(size: 12.5))
                    .foregroundStyle(palette.statusDanger.swiftUIColor)
                    .multilineTextAlignment(.center)
                    .padding(.vertical, 24)
            } else {
                ProgressView()
                    .controlSize(.regular)
                    .padding(.vertical, 48)
            }
        }
        .padding(20)
        .frame(width: 328)
        .background(
            RoundedRectangle(cornerRadius: 14)
                .fill(palette.bgElevated.swiftUIColor)
                .shadow(color: Color.black.opacity(0.18), radius: 10, x: 0, y: 5)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(palette.borderStrong.swiftUIColor, lineWidth: 1)
        )
    }

    private func copyEphemeralPairUri(_ uri: String) {
        let pb = NSPasteboard.general
        pb.clearContents()
        let item = NSPasteboardItem()
        item.setString(uri, forType: .string)
        item.setData(Data(), forType: Self.transientPasteboardType)
        item.setData(Data(), forType: Self.concealedPasteboardType)
        pb.writeObjects([item])
        viewModel.pairCopied = true
    }
}

/// Zero-dependency native CoreImage QR generator using software CIContext
/// to avoid Metal shader/device RSS overhead on cold start and QR open.
private enum CoreImageQrGenerator {
    private static let context = CIContext(options: [
        .useSoftwareRenderer: true,
        .cacheIntermediates: false
    ])

    static func render(payload: String) -> NSImage? {
        guard let data = payload.data(using: .utf8),
              let filter = CIFilter(name: "CIQRCodeGenerator") else {
            return nil
        }
        filter.setValue(data, forKey: "inputMessage")
        filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 6, y: 6))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else {
            return nil
        }
        return NSImage(
            cgImage: cgImage,
            size: NSSize(width: scaled.extent.width, height: scaled.extent.height)
        )
    }
}
