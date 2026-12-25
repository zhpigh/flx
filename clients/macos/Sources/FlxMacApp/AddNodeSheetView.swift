// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Native macOS `.sheet` for adding a subscription URL (`http://` / `https://`)
/// or pasting/scanning node share links & configs:
/// - Minimalist title + in-editor placeholder (zero redundant subtitle text, zero competitor names)
/// - Native macOS QR import: camera scan (when camera available), QR image picker, drag-and-drop
///   QR image onto input box, and smart clipboard paste (text OR QR image)
/// - Automatically dismisses on successful import with a lightweight Toast on the parent page
struct AddNodeSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isDropTargeted: Bool = false
    @State private var isCameraSheetPresented: Bool = false
    @State private var qrFeedbackText: String?
    @State private var isQrFeedbackError: Bool = false
    @State private var hasCamera: Bool = QrCameraAvailability.hasVideoCaptureDevice

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: AnyView {
        var editorItems: [AnyView] = [
            TextEditor(text: $viewModel.addInputText)
                .flxSetFont(flxFont(12, .regular, .monospaced))
                .scrollContentBackground(.hidden)
                .flxPad(8)
                .flxFlexFrame(minHeight: 128, maxHeight: 168)
                .ltrTechnicalField()
        ]
        if viewModel.addInputText.isEmpty {
            editorItems.append(AnyView(
                flxUi(localeStore, isDropTargeted ? "add.drop_qr_hint" : "add.placeholder", 12, .regular, isDropTargeted ? palette.accent : palette.textTertiary)
                    .flxPad(13, 10).allowsHitTesting(false)
            ))
        }
        var rows: [AnyView] = [
            palette.u(localeStore, _Uk.add_title, _fs(30, 2, 21)).flxTrack(-0.2),
            flxZList(alignment: .topLeading, editorItems)
                .craftBoxSurface(fill: palette.cardSurface, border: isDropTargeted ? palette.accent : palette.cardBorder, radius: 8, lineWidth: isDropTargeted ? 1.5 : 0.5)
                .onDrop(of: [.fileURL, .image, .png, .jpeg], isTargeted: $isDropTargeted) { handleImageDrop($0) }.flxAny()
        ]
        if let qrText = qrFeedbackText, !qrText.isEmpty {
            rows.append(Label(qrText, systemImage: isQrFeedbackError ? "exclamationmark.circle.fill" : "qrcode.viewfinder")
                .flxSetFont(flxFont(12, .medium)).flxFg(isQrFeedbackError ? palette.statusRed : palette.statusGreen))
        }
        if let err = viewModel.lastAddError, !err.isEmpty {
            rows.append(Label(err, systemImage: "xmark.circle.fill")
                .flxSetFont(flxFont(12)).flxFg(palette.statusRed).flxWrap())
        }
        let pasteBtn = palette.ub(localeStore, _Uk.add_paste_clipboard, "doc.on.clipboard", _bf(30, 10, 24, false, false)) { pasteFromClipboardOrQrImage() }
        let qrFileBtn = palette.ub(localeStore, _Uk.add_choose_qr_image, "photo", _bf(30, 10, 24, false, false)) { chooseQrImageFile() }
        let camBtn: AnyView? = hasCamera
            ? palette.ub(localeStore, _Uk.add_scan_camera, "qrcode.viewfinder", _bf(30, 10, 24, false, false)) { isCameraSheetPresented = true }
            : nil
        let toolsRow: AnyView = {
            if let camBtn {
                return flxFitH(
                    flxH4(6, pasteBtn.flxNoWrap(), qrFileBtn.flxNoWrap(), camBtn.flxNoWrap(), flxSpacer(4)),
                    flxV2(6, flxH3(6, pasteBtn, qrFileBtn, flxSpacer(0)), flxH2(6, camBtn, flxSpacer(0)))
                )
            }
            return flxFitH(
                flxH3(6, pasteBtn.flxNoWrap(), qrFileBtn.flxNoWrap(), flxSpacer(4)),
                flxV2(6, pasteBtn, qrFileBtn)
            )
        }()
        rows.append(toolsRow)
        let submitDisabled = viewModel.isAddingNodes || _flxTrim(viewModel.addInputText).isEmpty
        let footer = flxH3(8, flxSpacer(), AnyView(palette.ub(localeStore, _Uk.add_cancel, nil, _bf(32, 14, 24, false, false)) { dismiss() }.keyboardShortcut(.cancelAction)), AnyView(palette.pbt(localeStore.ui(viewModel.isAddingNodes ? "add.adding" : "add.submit"), nil, _bf(32, 16, 25, false, submitDisabled)) {
                    await viewModel.submitAddInput()
                    if viewModel.lastAddError == nil && !viewModel.isAddSheetPresented { dismiss() }
                }.keyboardShortcut(.defaultAction)))
        return flxVL(12, [flxScroll(.vertical, indicators: false, flxVL(14, rows)).flxFlexFrame(maxHeight: 360), footer])
            .flxPad(20).flxFrame(width: 472).flxFlexFrame(maxHeight: 460).flxFillBg(palette.stage)
            .flxSheet($isCameraSheetPresented) {
                AnyView(QrCameraCaptureView(
                    palette: palette, localeStore: localeStore,
                    onDetected: { isCameraSheetPresented = false; applyDecodedQr($0) },
                    onCancel: { isCameraSheetPresented = false }
                ))
            }
    }

    // MARK: - Smart Clipboard & QR Image Recognition

    private func pasteFromClipboardOrQrImage() {
        let pb = NSPasteboard.general
        clearQrFeedback()

        // 1. Check copied image file URLs first (e.g. Finder copy of a QR PNG/JPG/HEIC)
        if let urls = pb.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL],
           let imageURL = urls.first(where: { isSupportedImageURL($0) }) {
            decodeQrFromFile(imageURL)
            return
        }

        // 2. Check raw clipboard image data (screenshot / copied image)
        if let imgData = pb.data(forType: .png) ?? pb.data(forType: .tiff) {
            if let rawText = pb.string(forType: .string) {
                let text = SubscriptionImportHelper.normalizePastedText(rawText)
                if !text.isEmpty,
                   (TrafficFormatter.isSubscriptionUrl(text)
                    || SubscriptionImportHelper.isRecognizedDeepLink(text)
                    || text.contains("://")) {
                    viewModel.addInputText = text
                    return
                }
            }
            decodeQrFromData(imgData)
            return
        }

        // 3. Fall back to plain clipboard text (auto-trim leading/trailing whitespace & newlines)
        if let clip = pb.string(forType: .string) {
            viewModel.addInputText = SubscriptionImportHelper.normalizePastedText(clip)
        }
    }

    private func chooseQrImageFile() {
        clearQrFeedback()
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.png, .jpeg, .heic, .webP, .tiff, .image]
        if panel.runModal() == .OK, let url = panel.url {
            decodeQrFromFile(url)
        }
    }

    private func handleImageDrop(_ providers: [NSItemProvider]) -> Bool {
        clearQrFeedback()
        for provider in providers {
            if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                    let resolvedURL: URL?
                    if let url = item as? URL {
                        resolvedURL = url
                    } else if let data = item as? Data {
                        resolvedURL = URL(dataRepresentation: data, relativeTo: nil)
                    } else {
                        resolvedURL = nil
                    }
                    guard let fileURL = resolvedURL else { return }
                    DispatchQueue.main.async {
                        guard fileURL.isFileURL && isSupportedImageURL(fileURL) else {
                            showQrError(.unsupportedFormat)
                            return
                        }
                        decodeQrFromFile(fileURL)
                    }
                }
                return true
            }
            if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
                provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                    guard let data else { return }
                    DispatchQueue.main.async {
                        decodeQrFromData(data)
                    }
                }
                return true
            }
        }
        return false
    }

    private func decodeQrFromFile(_ url: URL) {
        guard url.isFileURL && isSupportedImageURL(url) else {
            showQrError(.unsupportedFormat)
            return
        }
        Task.detached(priority: .userInitiated) {
            let result = Result<String, Error> { try QrCodeDecoder.decode(fileURL: url) }
            await MainActor.run {
                handleQrDecodeResult(result)
            }
        }
    }

    private func decodeQrFromData(_ data: Data) {
        Task.detached(priority: .userInitiated) {
            let result = Result<String, Error> { try QrCodeDecoder.decode(imageData: data) }
            await MainActor.run {
                handleQrDecodeResult(result)
            }
        }
    }

    private func handleQrDecodeResult(_ result: Result<String, Error>) {
        switch result {
        case .success(let payload):
            applyDecodedQr(payload)
        case .failure(let error):
            showQrError(error as? QrCodeDecoder.DecodeError)
        }
    }

    private func applyDecodedQr(_ payload: String) {
        viewModel.addInputText = payload
        viewModel.lastAddError = nil
        qrFeedbackText = localeStore.ui(_Uk.add_qr_detected)
        isQrFeedbackError = false
    }

    private func showQrError(_ error: QrCodeDecoder.DecodeError? = nil) {
        switch error {
        case .imageTooLarge:
            qrFeedbackText = localeStore.ui(_Uk.add_qr_too_large)
        case .unsupportedFormat:
            qrFeedbackText = localeStore.ui(_Uk.add_qr_unsupported_file)
        default:
            qrFeedbackText = localeStore.ui(_Uk.add_qr_not_found)
        }
        isQrFeedbackError = true
    }

    private func clearQrFeedback() {
        qrFeedbackText = nil
        isQrFeedbackError = false
    }

    private func isSupportedImageURL(_ url: URL) -> Bool {
        let ext = _flxLow(url.pathExtension)
        return ["png", "jpg", "jpeg", "heic", "heif", "webp", "tiff", "tif", "bmp"].contains(ext)
    }
}
