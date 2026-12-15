// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Mode B ("Enter Code") panel for `PairDeviceSheetView` — supports camera-less Macs/servers
/// via manual paste, clipboard import, QR image decoding (`QrCodeDecoder`), and optional camera scan.
struct PairDeviceJoinPanel: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    @Binding var joinInput: String
    @Binding var localNotice: String?
    @Binding var isLocalNoticeError: Bool
    @Binding var isCameraPresented: Bool
    let onCancel: () -> Void

    var body: AnyView {
        AnyView(VStack(alignment: .leading, spacing: 12) {
            Text(localeStore.ui("pair.join_hint"))
                .font(.system(size: 12))
                .foregroundStyle(palette.textSecondary)
                .fixedSize(horizontal: false, vertical: true)

            TextField(localeStore.ui("pair.join_placeholder"), text: $joinInput)
                .textFieldStyle(.plain)
                .font(.system(size: 12, design: .monospaced))
                .foregroundStyle(palette.textPrimary)
                .ltrTechnicalField()
                .padding(.horizontal, 11)
                .frame(height: 36)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
                .onSubmit(submitJoinPairing)

            HStack(spacing: 8) {
                CraftBorderedButton(
                    title: localeStore.ui("pair.paste_clipboard"),
                    systemImage: "doc.on.clipboard",
                    height: 28,
                    horizontalPadding: 10,
                    palette: palette,
                    action: pasteFromClipboard
                )

                CraftBorderedButton(
                    title: localeStore.ui("add.choose_qr_image"),
                    systemImage: "photo",
                    height: 28,
                    horizontalPadding: 10,
                    palette: palette,
                    action: chooseQrImageFile
                )

                CraftBorderedButton(
                    title: localeStore.ui("add.scan_camera"),
                    systemImage: "qrcode.viewfinder",
                    height: 28,
                    horizontalPadding: 10,
                    palette: palette
                ) {
                    isCameraPresented = true
                }
                Spacer()
            }

            if let verified = viewModel.lastPairInspectResult {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        CraftStatusDot(color: palette.statusGreen, size: 6)
                        Text(
                            verified.neverExpires == true
                                ? localeStore.ui("pair.join_verified_permanent")
                                : localeStore.ui("pair.join_verified", params: ["secs": "\(verified.expiresInSecs)"])
                        )
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.statusGreen)
                    }
                    if !verified.relayUrl.isEmpty {
                        Text(localeStore.ui("pair.join_relay_info", params: ["relay": verified.relayUrl]))
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .ltrTechnicalField()
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .craftElevatedCard(palette: palette, cornerRadius: 9)
            } else if let err = viewModel.pairJoinError, !err.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusRed, size: 5.5)
                    Text(err)
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusRed)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else if let note = localNotice, !note.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(color: isLocalNoticeError ? palette.statusRed : palette.statusGreen, size: 5.5)
                    Text(note)
                        .font(.system(size: 11.5))
                        .foregroundStyle(isLocalNoticeError ? palette.statusRed : palette.textSecondary)
                }
            }

            HStack(spacing: 8) {
                Spacer()
                CraftBorderedButton(
                    title: localeStore.ui("add.cancel"),
                    height: 30,
                    horizontalPadding: 14,
                    palette: palette,
                    action: onCancel
                )
                .keyboardShortcut(.cancelAction)

                CraftPrimaryButton(
                    title: localeStore.ui(viewModel.isJoiningPair ? "pair.joining" : "pair.join_btn"),
                    height: 30,
                    horizontalPadding: 16,
                    fontSize: 12,
                    palette: palette,
                    disabled: viewModel.isJoiningPair || joinInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                    action: submitJoinPairing
                )
                .keyboardShortcut(.defaultAction)
            }
            .padding(.top, 4)
        })
    }

    private func submitJoinPairing() {
        let trimmed = joinInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !viewModel.isJoiningPair else { return }
        localNotice = nil
        Task { _ = await viewModel.inspectAndJoinPairingUri(trimmed) }
    }

    private func pasteFromClipboard() {
        if let text = NSPasteboard.general.string(forType: .string)?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !text.isEmpty {
            joinInput = text
            localNotice = nil
            viewModel.pairJoinError = nil
        } else {
            localNotice = localeStore.ui("pair.clipboard_empty")
            isLocalNoticeError = true
        }
    }

    private func chooseQrImageFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let decoded = try QrCodeDecoder.decode(fileURL: url)
            joinInput = decoded
            localNotice = localeStore.ui("add.qr_detected")
            isLocalNoticeError = false
            viewModel.pairJoinError = nil
        } catch let err as QrCodeDecoder.DecodeError {
            isLocalNoticeError = true
            switch err {
            case .imageTooLarge: localNotice = localeStore.ui("add.qr_too_large")
            case .unsupportedFormat: localNotice = localeStore.ui("add.qr_unsupported_file")
            default: localNotice = localeStore.ui("add.qr_not_found")
            }
        } catch {
            isLocalNoticeError = true
            localNotice = localeStore.ui("add.qr_not_found")
        }
    }
}
