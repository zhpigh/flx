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

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(localeStore.ui("add.title"))
                .font(.system(size: 15, weight: .semibold))
                .tracking(-0.2)
                .foregroundStyle(palette.textPrimary)

            ZStack(alignment: .topLeading) {
                TextEditor(text: $viewModel.addInputText)
                    .font(.system(size: 12, design: .monospaced))
                    .scrollContentBackground(.hidden)
                    .padding(8)
                    .frame(minHeight: 128, maxHeight: 168)
                    .ltrTechnicalField()

                if viewModel.addInputText.isEmpty {
                    Text(localeStore.ui(isDropTargeted ? "add.drop_qr_hint" : "add.placeholder"))
                        .font(.system(size: 12))
                        .foregroundStyle(isDropTargeted ? palette.accent : palette.textTertiary)
                        .padding(.horizontal, 13)
                        .padding(.vertical, 10)
                        .allowsHitTesting(false)
                }
            }
            .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(
                        isDropTargeted ? palette.accent : palette.cardBorder,
                        lineWidth: isDropTargeted ? 1.5 : 0.5
                    )
            }
            .onDrop(of: [.fileURL, .image, .png, .jpeg], isTargeted: $isDropTargeted) { providers in
                handleImageDrop(providers)
            }

            if let qrText = qrFeedbackText, !qrText.isEmpty {
                Label(qrText, systemImage: isQrFeedbackError ? "exclamationmark.circle.fill" : "qrcode.viewfinder")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(isQrFeedbackError ? palette.statusRed : palette.statusGreen)
            }

            if let err = viewModel.lastAddError, !err.isEmpty {
                Label(err, systemImage: "xmark.circle.fill")
                    .font(.system(size: 12))
                    .foregroundStyle(palette.statusRed)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: 6) {
                CraftBorderedButton(
                    title: localeStore.ui("add.paste_clipboard"),
                    systemImage: "doc.on.clipboard",
                    height: 30,
                    horizontalPadding: 10,
                    palette: palette
                ) {
                    pasteFromClipboardOrQrImage()
                }

                CraftBorderedButton(
                    title: localeStore.ui("add.choose_qr_image"),
                    systemImage: "photo",
                    height: 30,
                    horizontalPadding: 10,
                    palette: palette
                ) {
                    chooseQrImageFile()
                }

                if hasCamera {
                    CraftBorderedButton(
                        title: localeStore.ui("add.scan_camera"),
                        systemImage: "qrcode.viewfinder",
                        height: 30,
                        horizontalPadding: 10,
                        palette: palette
                    ) {
                        isCameraSheetPresented = true
                    }
                }

                Spacer(minLength: 4)
            }

            HStack(spacing: 8) {
                Spacer()

                CraftBorderedButton(
                    title: localeStore.ui("add.cancel"),
                    height: 32,
                    horizontalPadding: 14,
                    palette: palette
                ) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)

                let submitDisabled = viewModel.isAddingNodes
                    || viewModel.addInputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                CraftPrimaryButton(
                    title: localeStore.ui(viewModel.isAddingNodes ? "add.adding" : "add.submit"),
                    height: 32,
                    horizontalPadding: 16,
                    fontSize: 12.5,
                    palette: palette,
                    disabled: submitDisabled
                ) {
                    Task {
                        await viewModel.submitAddInput()
                        if viewModel.lastAddError == nil && !viewModel.isAddSheetPresented {
                            dismiss()
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 472)
        .background(palette.stage)
        .sheet(isPresented: $isCameraSheetPresented) {
            QrCameraCaptureView(
                palette: palette,
                localeStore: localeStore,
                onDetected: { payload in
                    isCameraSheetPresented = false
                    applyDecodedQr(payload)
                },
                onCancel: {
                    isCameraSheetPresented = false
                }
            )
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
            if let text = pb.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines),
               !text.isEmpty,
               (TrafficFormatter.isSubscriptionUrl(text) || text.contains("://")) {
                viewModel.addInputText = text
                return
            }
            decodeQrFromData(imgData)
            return
        }

        // 3. Fall back to plain clipboard text
        if let clip = pb.string(forType: .string) {
            viewModel.addInputText = clip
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
        qrFeedbackText = localeStore.ui("add.qr_detected")
        isQrFeedbackError = false
    }

    private func showQrError(_ error: QrCodeDecoder.DecodeError? = nil) {
        switch error {
        case .imageTooLarge:
            qrFeedbackText = localeStore.ui("add.qr_too_large")
        case .unsupportedFormat:
            qrFeedbackText = localeStore.ui("add.qr_unsupported_file")
        default:
            qrFeedbackText = localeStore.ui("add.qr_not_found")
        }
        isQrFeedbackError = true
    }

    private func clearQrFeedback() {
        qrFeedbackText = nil
        isQrFeedbackError = false
    }

    private func isSupportedImageURL(_ url: URL) -> Bool {
        let ext = url.pathExtension.lowercased()
        return ["png", "jpg", "jpeg", "heic", "heif", "webp", "tiff", "tif", "bmp"].contains(ext)
    }
}
