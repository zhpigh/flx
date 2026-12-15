// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

private enum PairSheetMode: String, CaseIterable, Identifiable {
    case share
    case join

    var id: String { rawValue }
}

/// Dual-mode native macOS `.sheet` for device pairing (camera-optional):
/// - Mode A (`Share Code`): QR code + selectable/1-click-copy Pairing Link & Short Code + expiry + Regenerate
/// - Mode B (`Enter Code`): delegated to `PairDeviceJoinPanel` (manual paste + clipboard + QR image + camera)
/// - Strictly upholds L-014: plaintext URI stays in memory only, clipboard writes attach
///   `TransientType` + `ConcealedType` markers, zero leakage to `lastEnvelope` or disk.
struct PairDeviceSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var mode: PairSheetMode = .share
    @State private var copiedShortCode: Bool = false
    @State private var joinInput: String = ""
    @State private var localNotice: String?
    @State private var isLocalNoticeError: Bool = false
    @State private var isCameraPresented: Bool = false
    @State private var showAdvancedRelay: Bool = false

    private static let transientPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
    private static let concealedPasteboardType = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center, spacing: 10) {
                Text(localeStore.ui("pair.modal_title"))
                    .font(.system(size: 15, weight: .semibold))
                    .tracking(-0.2)
                    .foregroundStyle(palette.textPrimary)

                Spacer(minLength: 8)

                CraftSegmentedControl(
                    options: PairSheetMode.allCases,
                    selection: mode,
                    label: { localeStore.ui($0 == .share ? "pair.mode_share" : "pair.mode_join") },
                    palette: palette,
                    compact: true
                ) { next in
                    mode = next
                    localNotice = nil
                    if next == .share && viewModel.activePairSession == nil && !viewModel.isCreatingPair {
                        Task { await viewModel.createPairingCode() }
                    }
                }
            }

            if mode == .share {
                shareModeBody
            } else {
                PairDeviceJoinPanel(
                    viewModel: viewModel,
                    palette: palette,
                    localeStore: localeStore,
                    joinInput: $joinInput,
                    localNotice: $localNotice,
                    isLocalNoticeError: $isLocalNoticeError,
                    isCameraPresented: $isCameraPresented,
                    onCancel: { dismiss() }
                )
            }
        }
        .padding(20)
        .frame(width: 448)
        .background(palette.stage)
        .onAppear {
            mode = viewModel.pairSheetInitialJoinMode ? .join : .share
        }
        .sheet(isPresented: $isCameraPresented) {
            QrCameraCaptureView(
                palette: palette,
                localeStore: localeStore,
                onDetected: { payload in
                    isCameraPresented = false
                    joinInput = payload
                    localNotice = localeStore.ui("add.qr_detected")
                    isLocalNoticeError = false
                },
                onCancel: {
                    isCameraPresented = false
                }
            )
        })
    }

    private var shareModeBody: AnyView {
        if let session = viewModel.activePairSession {
            return AnyView(VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .top, spacing: 14) {
                if let qrImage = CoreImageQrGenerator.render(payload: session.effectiveQrPayload) {
                    Image(nsImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .frame(width: 142, height: 142)
                        .padding(10)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(Color.white)
                                .shadow(
                                    color: Color.black.opacity(palette.isDark ? 0.28 : 0.07),
                                    radius: 8,
                                    x: 0,
                                    y: 3
                                )
                        )
                        .overlay {
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(Color.black.opacity(0.06), lineWidth: 0.5)
                        }
                }

                VStack(alignment: .leading, spacing: 10) {
                    copyableCredentialBlock(
                        label: localeStore.ui("pair.link_label"),
                        value: session.effectivePairLink,
                        buttonTitle: localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy_link"),
                        isCopied: viewModel.pairCopied
                    ) {
                        copySecretString(session.effectivePairLink)
                        viewModel.pairCopied = true
                        copiedShortCode = false
                    }

                    let shortCode = (session.shortCode?.isEmpty == false)
                        ? session.shortCode!
                        : AppViewModel.formatShortPairingCode(from: session.routingTag)
                    copyableCredentialBlock(
                        label: localeStore.ui("pair.short_code_label"),
                        value: shortCode,
                        buttonTitle: localeStore.ui(copiedShortCode ? "pair.copied" : "pair.copy_short"),
                        isCopied: copiedShortCode
                    ) {
                        copySecretString(shortCode)
                        copiedShortCode = true
                    }

                    Text(localeStore.ui("pair.permanent_hint"))
                        .font(.system(size: 11))
                        .foregroundStyle(palette.textTertiary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            Text(localeStore.ui("pair.scan_hint"))
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary)

            advancedRelayDisclosure

            HStack(spacing: 8) {
                CraftBorderedButton(
                    title: localeStore.ui("pair.regenerate"),
                    systemImage: "arrow.clockwise",
                    height: 30,
                    horizontalPadding: 12,
                    palette: palette,
                    disabled: viewModel.isCreatingPair
                ) {
                    copiedShortCode = false
                    Task { await viewModel.regeneratePairingCredential() }
                }

                Spacer()

                CraftBorderedButton(
                    title: localeStore.ui("pair.done"),
                    height: 30,
                    horizontalPadding: 14,
                    palette: palette
                ) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)

                CraftPrimaryButton(
                    title: localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy_link"),
                    systemImage: viewModel.pairCopied ? "checkmark" : "doc.on.doc",
                    height: 30,
                    horizontalPadding: 14,
                    fontSize: 12,
                    palette: palette
                ) {
                    copySecretString(session.effectivePairLink)
                    viewModel.pairCopied = true
                    copiedShortCode = false
                }
                .keyboardShortcut(.defaultAction)
            }
            })
        } else if let err = viewModel.pairError {
            return AnyView(VStack(spacing: 12) {
                Text(err)
                    .font(.system(size: 12))
                    .foregroundStyle(palette.statusRed)
                    .multilineTextAlignment(.center)
                    .padding(.vertical, 20)
                HStack {
                    Spacer()
                    CraftBorderedButton(title: localeStore.ui("pair.regenerate"), height: 30, horizontalPadding: 12, palette: palette) {
                        Task { await viewModel.createPairingCode() }
                    }
                    CraftBorderedButton(title: localeStore.ui("pair.done"), height: 30, horizontalPadding: 14, palette: palette) {
                        dismiss()
                    }
                    .keyboardShortcut(.cancelAction)
                }
            })
        } else {
            return AnyView(VStack(spacing: 12) {
                ProgressView()
                    .controlSize(.regular)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 44)
                HStack {
                    Spacer()
                    CraftBorderedButton(title: localeStore.ui("pair.done"), height: 30, horizontalPadding: 14, palette: palette) {
                        dismiss()
                    }
                    .keyboardShortcut(.cancelAction)
                }
            })
        }
    }

    private var advancedRelayDisclosure: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 6) {
            Button {
                showAdvancedRelay.toggle()
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: showAdvancedRelay ? "chevron.down" : "chevron.right")
                        .font(.system(size: 9.5, weight: .semibold))
                    Text(localeStore.ui("pair.advanced_relay"))
                        .font(.system(size: 11))
                }
                .foregroundStyle(palette.textTertiary)
            }
            .buttonStyle(.plain)

            if showAdvancedRelay {
                TextField("https://relay.flx.example", text: $viewModel.pairRelayInput)
                    .textFieldStyle(.plain)
                    .font(.system(size: 11.5, design: .monospaced))
                    .foregroundStyle(palette.textPrimary)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 6)
                    .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 7, lineWidth: 0.75)
                    .ltrTechnicalField()
            }
        })
    }

    private func copyableCredentialBlock(
        label: String,
        value: String,
        buttonTitle: String,
        isCopied: Bool,
        onCopy: @escaping () -> Void
    ) -> AnyView {
        AnyView(VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(label)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(palette.textSecondary)
                Spacer()
                Button(action: onCopy) {
                    HStack(spacing: 3) {
                        Image(systemName: isCopied ? "checkmark" : "doc.on.doc")
                            .font(.system(size: 10, weight: .semibold))
                        Text(buttonTitle)
                            .font(.system(size: 10.5, weight: .medium))
                    }
                    .foregroundStyle(isCopied ? palette.statusGreen : palette.accent)
                }
                .buttonStyle(.plain)
            }

            Text(value)
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(1)
                .truncationMode(.middle)
                .textSelection(.enabled)
                .ltrTechnicalField()
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 8)
                .frame(height: 28)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7)
        })
    }

    private func copySecretString(_ text: String) {
        let pb = NSPasteboard.general
        pb.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: Self.transientPasteboardType)
        item.setData(Data(), forType: Self.concealedPasteboardType)
        pb.writeObjects([item])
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
