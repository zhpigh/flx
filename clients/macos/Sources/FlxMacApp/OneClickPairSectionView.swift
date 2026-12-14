// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

/// Wave 8B One-Click Pairing (`flx://pair`) SwiftUI section with zero-dependency CoreImage QR.
/// L-014 Security Invariant: `flx://pair?...` URI lives transiently in memory only;
/// status UI displays `token_fingerprint` only and never persists or logs plaintext URIs.
struct OneClickPairSectionView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: "qrcode")
                    .font(.system(size: 12.5, weight: .regular))
                    .foregroundStyle(palette.accent.swiftUIColor)
                Text(localeStore.ui("pair.title"))
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Spacer(minLength: 4)
                Button {
                    Task { await viewModel.createPairingCode() }
                } label: {
                    Text(localeStore.ui(viewModel.isCreatingPair ? "pair.generating" : "pair.generate"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(palette.accent.swiftUIColor)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(
                            RoundedRectangle(cornerRadius: 5)
                                .fill(palette.accentSubtle.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .disabled(viewModel.isCreatingPair)
            }

            if let err = viewModel.pairError {
                Text(err)
                    .font(.system(size: 11))
                    .foregroundStyle(palette.statusDanger.swiftUIColor)
                    .lineLimit(2)
            }

            if let session = viewModel.activePairSession {
                pairingCard(session)
            } else {
                Text(localeStore.ui("pair.hint"))
                    .font(.system(size: 11))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .lineSpacing(1.5)
            }
        }
    }

    private func pairingCard(_ session: PairCreateResult) -> some View {
        let remSecs = viewModel.remainingPairSeconds(for: session)
        return HStack(alignment: .top, spacing: 10) {
            if let qrImage = CoreImageQrGenerator.render(payload: session.uri) {
                Image(nsImage: qrImage)
                    .interpolation(.none)
                    .resizable()
                    .scaledToFit()
                    .frame(width: 96, height: 96)
                    .padding(6)
                    .background(
                        RoundedRectangle(cornerRadius: 7)
                            .fill(Color.white)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 7)
                            .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
                    )
            }

            VStack(alignment: .leading, spacing: 5) {
                Text(localeStore.ui("pair.fingerprint"))
                    .font(.system(size: 10))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                Text(session.shortTokenFingerprint)
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                    .ltrTechnicalField()

                Text(localeStore.ui("pair.expires_in", params: ["secs": "\(remSecs)"]))
                    .font(.system(size: 10.5, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .ltrTechnicalField()

                if session.authDomainSeparated {
                    Text(localeStore.ui("pair.domain_sep"))
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(palette.statusSuccess.swiftUIColor)
                }

                HStack(spacing: 6) {
                    Button {
                        copyEphemeralPairUri(session.uri)
                    } label: {
                        Text(localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy"))
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(palette.accentContrast.swiftUIColor)
                            .padding(.horizontal, 9)
                            .frame(height: 24)
                            .background(
                                RoundedRectangle(cornerRadius: 5)
                                    .fill(palette.accent.swiftUIColor)
                            )
                    }
                    .buttonStyle(.plain)

                    Button {
                        viewModel.clearPairingCode()
                    } label: {
                        Text(localeStore.ui("pair.clear"))
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                            .padding(.horizontal, 8)
                            .frame(height: 24)
                            .background(
                                RoundedRectangle(cornerRadius: 5)
                                    .fill(palette.bgSubtle.swiftUIColor)
                            )
                    }
                    .buttonStyle(.plain)
                }
                .padding(.top, 2)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(9)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(palette.bgRaised.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private static let transientPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
    private static let concealedPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")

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

/// Zero-dependency native CoreImage QR generator (0 bundle size increase).
/// Deferred software CIContext avoids Metal shader/device RSS overhead on cold start and QR open.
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
        return NSImage(cgImage: cgImage, size: NSSize(width: scaled.extent.width, height: scaled.extent.height))
    }
}
