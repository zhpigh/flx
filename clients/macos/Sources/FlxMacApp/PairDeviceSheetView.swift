// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

/// Native macOS `.sheet` for QR device pairing:
/// - Centered CoreImage QR code + plain human hint + expiry countdown
/// - Native `.borderedProminent` Copy Pairing Code + `.cancelAction` Done buttons
/// - Strictly upholds L-014: plaintext URI stays in memory only, never enters `lastEnvelope`,
///   and clipboard writes attach `TransientType` + `ConcealedType` markers.
struct PairDeviceSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore

    private static let transientPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
    private static let concealedPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")

    var body: some View {
        VStack(spacing: 16) {
            Text(localeStore.ui("pair.modal_title"))
                .font(.headline)

            if let session = viewModel.activePairSession {
                if let qrImage = CoreImageQrGenerator.render(payload: session.uri) {
                    Image(nsImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 176, height: 176)
                        .padding(12)
                        .background(Color.white, in: RoundedRectangle(cornerRadius: 10))
                }

                VStack(spacing: 4) {
                    Text(localeStore.ui("pair.scan_hint"))
                        .font(.subheadline)
                        .multilineTextAlignment(.center)

                    let remSecs = viewModel.remainingPairSeconds(for: session)
                    Text(localeStore.ui("pair.expires_in", params: ["secs": "\(remSecs)"]))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }

                HStack(spacing: 10) {
                    Button(localeStore.ui("pair.done"), role: .cancel) {
                        dismiss()
                    }
                    .keyboardShortcut(.cancelAction)

                    Button {
                        copyEphemeralPairUri(session.uri)
                    } label: {
                        Label(
                            localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy"),
                            systemImage: viewModel.pairCopied ? "checkmark" : "doc.on.doc"
                        )
                    }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                }
            } else if let err = viewModel.pairError {
                Text(err)
                    .font(.callout)
                    .foregroundStyle(.red)
                    .multilineTextAlignment(.center)
                    .padding(.vertical, 24)

                Button(localeStore.ui("pair.done"), role: .cancel) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
            } else {
                ProgressView()
                    .controlSize(.regular)
                    .padding(.vertical, 44)

                Button(localeStore.ui("pair.done"), role: .cancel) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(24)
        .frame(width: 320)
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
