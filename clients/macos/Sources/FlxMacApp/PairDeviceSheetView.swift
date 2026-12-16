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
        FlxVStack(alignment: .leading, spacing: 14) {
            FlxHStack(alignment: .center, spacing: 10) {
                flxText(localeStore.ui("pair.modal_title"), 15, .semibold, palette.textPrimary)
                    .flxTrack(-0.2)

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
        .flxPad(20)
        .flxFrame(width: 448)
        .flxFillBg(palette.stage)
        .flxOnAppear {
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
        }
        .flxAny()
    }

    private var shareModeBody: AnyView {
        if let session = viewModel.activePairSession {
            return FlxVStack(alignment: .leading, spacing: 14) {
                FlxHStack(alignment: .top, spacing: 14) {
                if let qrImage = CoreImageQrGenerator.render(payload: session.effectiveQrPayload) {
                    Image(nsImage: qrImage)
                        .interpolation(.none)
                        .resizable()
                        .scaledToFit()
                        .flxFrame(width: 142, height: 142)
                        .flxPad(10)
                        .background(
                            flxRR(12)
                                .fill(Color.white)
                                .shadow(
                                    color: Color.black.opacity(palette.isDark ? 0.28 : 0.07),
                                    radius: 8,
                                    x: 0,
                                    y: 3
                                )
                        )
                        .overlay {
                            flxRR(12)
                                .strokeBorder(Color.black.opacity(0.06), lineWidth: 0.5)
                        }
                }

                FlxVStack(alignment: .leading, spacing: 10) {
                    copyableCredentialBlock(
                        label: localeStore.ui("pair.link_label"),
                        value: Self.desensitizedPairLink(session.effectivePairLink),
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

                    flxText(localeStore.ui("pair.permanent_hint"), 11, .regular, palette.textTertiary)
                        .flxFixed(horizontal: false, vertical: true)
                }
                .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            }

            flxText(localeStore.ui("pair.scan_hint"), 11.5, .regular, palette.textSecondary)

            advancedRelayDisclosure

            FlxHStack(spacing: 8) {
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
            }
        } else if let err = viewModel.pairError {
            return FlxVStack(spacing: 12) {
                flxText(err, 12, .regular, palette.statusRed)
                    .flxTextAlign(.center)
                    .flxPad(.vertical, 20)
                FlxHStack {
                    Spacer()
                    CraftBorderedButton(title: localeStore.ui("pair.regenerate"), height: 30, horizontalPadding: 12, palette: palette) {
                        Task { await viewModel.createPairingCode() }
                    }
                    CraftBorderedButton(title: localeStore.ui("pair.done"), height: 30, horizontalPadding: 14, palette: palette) {
                        dismiss()
                    }
                    .keyboardShortcut(.cancelAction)
                }
            }
        } else {
            return FlxVStack(spacing: 12) {
                ProgressView()
                    .controlSize(.regular)
                    .flxFlexFrame(maxWidth: .infinity)
                    .flxPad(.vertical, 44)
                FlxHStack {
                    Spacer()
                    CraftBorderedButton(title: localeStore.ui("pair.done"), height: 30, horizontalPadding: 14, palette: palette) {
                        dismiss()
                    }
                    .keyboardShortcut(.cancelAction)
                }
            }
        }
    }

    private var advancedRelayDisclosure: AnyView {
        FlxVStack(alignment: .leading, spacing: 6) {
            FlxBtn {
                showAdvancedRelay.toggle()
            } label: {
                FlxHStack(spacing: 5) {
                    flxIcon(showAdvancedRelay ? "chevron.down" : "chevron.right", 9.5, .semibold, palette.textTertiary)
                    flxText(localeStore.ui("pair.advanced_relay"), 11, .regular, palette.textTertiary)
                }
            }

            if showAdvancedRelay {
                TextField("https://relay.flx.example", text: $viewModel.pairRelayInput)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(11.5, .regular, .monospaced))
                    .flxFg(palette.textPrimary)
                    .flxPad(flxEdge(9, 6))
                    .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 7, lineWidth: 0.75)
                    .ltrTechnicalField()
            }
        }
    }

    private func copyableCredentialBlock(
        label: String,
        value: String,
        buttonTitle: String,
        isCopied: Bool,
        onCopy: @escaping () -> Void
    ) -> AnyView {
        FlxVStack(alignment: .leading, spacing: 4) {
            FlxHStack {
                flxText(label, 11, .medium, palette.textSecondary)
                Spacer()
                let copyFg = isCopied ? palette.statusGreen : palette.accent
                FlxBtn(action: onCopy) {
                    FlxHStack(spacing: 3) {
                        flxIcon(isCopied ? "checkmark" : "doc.on.doc", 10, .semibold, copyFg)
                        flxText(buttonTitle, 10.5, .medium, copyFg)
                    }
                }
            }

            flxText(value, 11, .regular, palette.textPrimary, .monospaced)
                .flxLineLimit(1, trunc: .tail)
                .textSelection(.enabled)
                .ltrTechnicalField()
                .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                .flxPad(.horizontal, 8)
                .flxFrame(height: 28)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7)
        }
    }

    private static func desensitizedPairLink(_ raw: String) -> String {
        guard let qIdx = raw.firstIndex(of: "?") else {
            return raw.count > 18 ? "\(raw.prefix(18))••••••" : raw
        }
        let schemeAndPath = String(raw[..<qIdx])
        let query = String(raw[raw.index(after: qIdx)...])
        let versionPart = query.split(separator: "&").first(where: { $0.hasPrefix("v=") }).map(String.init)
        if let v = versionPart {
            return "\(schemeAndPath)?\(v)&token=••••••"
        }
        return "\(schemeAndPath)?token=••••••"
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
