// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

private enum PairSheetMode: String { case share, join }

/// Dual-mode native macOS `.sheet` for device pairing (camera-optional).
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
    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }

    var body: AnyView {
        let p = palette
        let header = flxHList(alignment: .center, spacing: 10, [
            flxText(localeStore.ui("pair.modal_title"), 15, .semibold, p.textPrimary).flxTrack(-0.2),
            flxSpacer(8),
            flxSegmented(labels: [localeStore.ui("pair.mode_share"), localeStore.ui("pair.mode_join")], selected: mode == .share ? 0 : 1, palette: p, compact: true) { idx in
                let next: PairSheetMode = idx == 0 ? .share : .join
                mode = next; localNotice = nil
                if next == .share && viewModel.activePairSession == nil && !viewModel.isCreatingPair {
                    flxTask { await viewModel.createPairingCode() }
                }
            }
        ])
        let content: AnyView = mode == .share
            ? shareModeBody(p)
            : PairDeviceJoinPanel(
                viewModel: viewModel, palette: p, localeStore: localeStore,
                joinInput: $joinInput, localNotice: $localNotice, isLocalNoticeError: $isLocalNoticeError,
                isCameraPresented: $isCameraPresented, onCancel: { dismiss() }
            )
        return flxVList(alignment: .leading, spacing: 14, [header, content])
            .flxPad(20).flxFrame(width: 448).flxFillBg(p.stage)
            .flxOnAppear { mode = viewModel.pairSheetInitialJoinMode ? .join : .share }
            .sheet(isPresented: $isCameraPresented) {
                QrCameraCaptureView(
                    palette: p, localeStore: localeStore,
                    onDetected: { payload in
                        isCameraPresented = false; joinInput = payload
                        localNotice = localeStore.ui("add.qr_detected"); isLocalNoticeError = false
                    },
                    onCancel: { isCameraPresented = false }
                )
            }
            .flxAny()
    }

    @inline(never)
    private func shareModeBody(_ p: FlxCraftPalette) -> AnyView {
        if let session = viewModel.activePairSession {
            var topItems: [AnyView] = []
            if let qrImage = CoreImageQrGenerator.render(payload: session.effectiveQrPayload) {
                topItems.append(AnyView(Image(nsImage: qrImage).interpolation(.none).resizable().scaledToFit()
                    .flxFrame(width: 142, height: 142).flxPad(10)
                    .background(flxRR(12).fill(Color.white).shadow(color: Color.black.opacity(p.isDark ? 0.28 : 0.07), radius: 8, x: 0, y: 3))
                    .overlay { flxRR(12).strokeBorder(Color.black.opacity(0.06), lineWidth: 0.5) }))
            }
            let shortCode: String
            if let code = session.shortCode, !code.isEmpty {
                shortCode = code
            } else {
                shortCode = AppViewModel.formatShortPairingCode(from: session.routingTag)
            }
            topItems.append(flxVList(alignment: .leading, spacing: 10, [
                copyableCredentialBlock(label: localeStore.ui("pair.link_label"), value: Self.desensitizedPairLink(session.effectivePairLink), buttonTitle: localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy_link"), isCopied: viewModel.pairCopied, p: p) {
                    copySecretString(session.effectivePairLink); viewModel.pairCopied = true; copiedShortCode = false
                },
                copyableCredentialBlock(label: localeStore.ui("pair.short_code_label"), value: shortCode, buttonTitle: localeStore.ui(copiedShortCode ? "pair.copied" : "pair.copy_short"), isCopied: copiedShortCode, p: p) {
                    copySecretString(shortCode); copiedShortCode = true
                },
                flxText(localeStore.ui("pair.permanent_hint"), 11, .regular, p.textTertiary).flxFixed(horizontal: false, vertical: true)
            ]).flxFlexFrame(maxWidth: .infinity, alignment: .leading))

            var advItems: [AnyView] = [
                _flxPlainBtn(flxHList(spacing: 5, [
                    flxIcon(showAdvancedRelay ? "chevron.down" : "chevron.right", 9.5, .semibold, p.textTertiary),
                    flxText(localeStore.ui("pair.advanced_relay"), 11, .regular, p.textTertiary)
                ])) { showAdvancedRelay.toggle() }
            ]
            if showAdvancedRelay {
                let relayPlaceholder: String = "https://relay.flx.example"
                advItems.append(TextField(relayPlaceholder, text: $viewModel.pairRelayInput)
                    .flxPlainTextField().flxSetFont(flxFont(11.5, .regular, .monospaced)).flxFg(p.textPrimary)
                    .flxPad(flxEdge(9, 6)).craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 7, lineWidth: 0.75).ltrTechnicalField())
            }
            return flxVList(alignment: .leading, spacing: 14, [
                flxHList(alignment: .top, spacing: 14, topItems),
                flxText(localeStore.ui("pair.scan_hint"), 11.5, .regular, p.textSecondary),
                flxVList(alignment: .leading, spacing: 6, advItems),
                flxHList(spacing: 8, [
                    CraftBorderedButton(title: localeStore.ui("pair.regenerate"), systemImage: "arrow.clockwise", height: 30, horizontalPadding: 12, palette: p, disabled: viewModel.isCreatingPair) {
                        copiedShortCode = false; flxTask { await viewModel.regeneratePairingCredential() }
                    },
                    flxSpacer(),
                    AnyView(CraftBorderedButton(title: localeStore.ui("pair.done"), height: 30, horizontalPadding: 14, palette: p) { dismiss() }.keyboardShortcut(.cancelAction)),
                    AnyView(CraftPrimaryButton(title: localeStore.ui(viewModel.pairCopied ? "pair.copied" : "pair.copy_link"), systemImage: viewModel.pairCopied ? "checkmark" : "doc.on.doc", height: 30, horizontalPadding: 14, fontSize: 12, palette: p) {
                        copySecretString(session.effectivePairLink); viewModel.pairCopied = true; copiedShortCode = false
                    }.keyboardShortcut(.defaultAction))
                ])
            ])
        }
        let body: AnyView = viewModel.pairError.map {
            flxText($0, 12, .regular, p.statusRed).flxTextAlign(.center).flxPad(.vertical, 20)
        } ?? AnyView(ProgressView().controlSize(.regular)).flxFlexFrame(maxWidth: .infinity).flxPad(.vertical, 44)
        var actions: [AnyView] = [flxSpacer()]
        if viewModel.pairError != nil {
            actions.append(CraftBorderedButton(title: localeStore.ui("pair.regenerate"), height: 30, horizontalPadding: 12, palette: p) { flxTask { await viewModel.createPairingCode() } })
        }
        actions.append(AnyView(CraftBorderedButton(title: localeStore.ui("pair.done"), height: 30, horizontalPadding: 14, palette: p) { dismiss() }.keyboardShortcut(.cancelAction)))
        return flxVList(spacing: 12, [body, flxHList(spacing: 8, actions)])
    }

    @inline(never)
    private func copyableCredentialBlock(label: String, value: String, buttonTitle: String, isCopied: Bool, p: FlxCraftPalette, onCopy: @escaping () -> Void) -> AnyView {
        let copyFg = isCopied ? p.statusGreen : p.accent
        return flxVList(alignment: .leading, spacing: 4, [
            flxHList(spacing: 6, [
                flxText(label, 11, .medium, p.textSecondary),
                flxSpacer(),
                _flxPlainBtn(flxHList(spacing: 3, [flxIcon(isCopied ? "checkmark" : "doc.on.doc", 10, .semibold, copyFg), flxText(buttonTitle, 10.5, .medium, copyFg)]), action: onCopy)
            ]),
            flxText(value, 11, .regular, p.textPrimary, .monospaced)
                .flxLineLimit(1, trunc: .tail).textSelection(.enabled).ltrTechnicalField()
                .flxFlexFrame(maxWidth: .infinity, alignment: .leading).flxPad(.horizontal, 8).flxFrame(height: 28)
                .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7)
        ])
    }

    private static func desensitizedPairLink(_ raw: String) -> String {
        guard let qIdx = raw.firstIndex(of: "?") else { return raw.count > 18 ? "\(raw.prefix(18))••••••" : raw }
        let schemeAndPath = String(raw[..<qIdx])
        let query = String(raw[raw.index(after: qIdx)...])
        if let v = query.split(separator: "&").first(where: { $0.hasPrefix("v=") }).map(String.init) {
            return "\(schemeAndPath)?\(v)&token=••••••"
        }
        return "\(schemeAndPath)?token=••••••"
    }

    private func copySecretString(_ text: String) {
        let pb = NSPasteboard.general; pb.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: Self.transientPasteboardType)
        item.setData(Data(), forType: Self.concealedPasteboardType)
        pb.writeObjects([item])
    }
}

private enum CoreImageQrGenerator {
    private static let context = CIContext(options: [.useSoftwareRenderer: true, .cacheIntermediates: false])
    static func render(payload: String) -> NSImage? {
        guard let data = payload.data(using: .utf8), let filter = CIFilter(name: "CIQRCodeGenerator") else { return nil }
        filter.setValue(data, forKey: "inputMessage"); filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 6, y: 6))
        guard let cgImage = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        return NSImage(cgImage: cgImage, size: NSSize(width: scaled.extent.width, height: scaled.extent.height))
    }
}
