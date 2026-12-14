// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

/// Native macOS `.sheet` for QR device pairing:
/// - Clean high-contrast pure-white rounded QR card (`12 pt`) with subtle shadow + plain human hint
/// - Single-accent Copy Pairing Code button + quiet Done button
/// - Strictly upholds L-014: plaintext URI stays in memory only, never enters `lastEnvelope`,
///   and clipboard writes attach `TransientType` + `ConcealedType` markers. Zero technical hashes.
struct PairDeviceSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    private static let transientPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
    private static let concealedPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(spacing: 16) {
            Text(localeStore.ui("pair.modal_title"))
                .font(.system(size: 15, weight: .semibold))
                .tracking(-0.2)
                .foregroundStyle(palette.textPrimary)

            if let session = viewModel.activePairSession {
                if let qrImage = CoreImageQrGenerator.render(payload: session.uri) {
                    Image(nsImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 176, height: 176)
                        .padding(12)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(Color.white)
                                .shadow(
                                    color: Color.black.opacity(palette.isDark ? 0.28 : 0.07),
                                    radius: 10,
                                    x: 0,
                                    y: 4
                                )
                        )
                        .overlay {
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(Color.black.opacity(0.06), lineWidth: 0.5)
                        }
                }

                VStack(spacing: 4) {
                    Text(localeStore.ui("pair.scan_hint"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(palette.textPrimary)
                        .multilineTextAlignment(.center)

                    let remSecs = viewModel.remainingPairSeconds(for: session)
                    Text(localeStore.ui("pair.expires_in", params: ["secs": "\(remSecs)"]))
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(palette.textSecondary)
                }

                HStack(spacing: 8) {
                    CraftBorderedButton(
                        title: localeStore.ui("pair.done"),
                        height: 32,
                        horizontalPadding: 16,
                        palette: palette
                    ) {
                        dismiss()
                    }
                    .keyboardShortcut(.cancelAction)

                    CraftPrimaryButton(
                        title: localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy"),
                        systemImage: viewModel.pairCopied ? "checkmark" : "doc.on.doc",
                        height: 32,
                        horizontalPadding: 14,
                        fontSize: 12.5,
                        palette: palette
                    ) {
                        copyEphemeralPairUri(session.uri)
                    }
                    .keyboardShortcut(.defaultAction)
                }
                .padding(.top, 2)
            } else if let err = viewModel.pairError {
                Text(err)
                    .font(.system(size: 12.5))
                    .foregroundStyle(palette.statusRed)
                    .multilineTextAlignment(.center)
                    .padding(.vertical, 24)

                CraftBorderedButton(
                    title: localeStore.ui("pair.done"),
                    height: 32,
                    horizontalPadding: 16,
                    palette: palette
                ) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
            } else {
                ProgressView()
                    .controlSize(.regular)
                    .padding(.vertical, 44)

                CraftBorderedButton(
                    title: localeStore.ui("pair.done"),
                    height: 32,
                    horizontalPadding: 16,
                    palette: palette
                ) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)
            }
        }
        .padding(24)
        .frame(width: 312)
        .background(palette.cardSurface)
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
