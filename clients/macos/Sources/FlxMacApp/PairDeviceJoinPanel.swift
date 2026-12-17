// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Mode B ("Enter Code") panel for `PairDeviceSheetView` — supports camera-less Macs/servers
/// via manual paste, clipboard import, QR image decoding (`QrCodeDecoder`), and optional camera scan.
@MainActor @inline(never)
func PairDeviceJoinPanel(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    joinInput: Binding<String>,
    localNotice: Binding<String?>,
    isLocalNoticeError: Binding<Bool>,
    isCameraPresented: Binding<Bool>,
    onCancel: @escaping () -> Void
) -> AnyView {
    let submitJoinPairing: () -> Void = {
        let trimmed = joinInput.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !viewModel.isJoiningPair else { return }
        localNotice.wrappedValue = nil
        Task { _ = await viewModel.inspectAndJoinPairingUri(trimmed) }
    }

    let pasteFromClipboard: () -> Void = {
        if let text = NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines),
           !text.isEmpty {
            joinInput.wrappedValue = text
            localNotice.wrappedValue = nil
            viewModel.pairJoinError = nil
        } else {
            localNotice.wrappedValue = localeStore.ui("pair.clipboard_empty")
            isLocalNoticeError.wrappedValue = true
        }
    }

    let chooseQrImageFile: () -> Void = {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true; panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false; panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            joinInput.wrappedValue = try QrCodeDecoder.decode(fileURL: url)
            localNotice.wrappedValue = localeStore.ui("add.qr_detected")
            isLocalNoticeError.wrappedValue = false
            viewModel.pairJoinError = nil
        } catch let err as QrCodeDecoder.DecodeError {
            isLocalNoticeError.wrappedValue = true
            switch err {
            case .imageTooLarge: localNotice.wrappedValue = localeStore.ui("add.qr_too_large")
            case .unsupportedFormat: localNotice.wrappedValue = localeStore.ui("add.qr_unsupported_file")
            default: localNotice.wrappedValue = localeStore.ui("add.qr_not_found")
            }
        } catch {
            isLocalNoticeError.wrappedValue = true
            localNotice.wrappedValue = localeStore.ui("add.qr_not_found")
        }
    }

    return FlxVStack(alignment: .leading, spacing: 12) {
        flxText(localeStore.ui("pair.join_hint"), 12, .regular, palette.textSecondary)
            .flxFixed(horizontal: false, vertical: true)

        TextField(localeStore.ui("pair.join_placeholder"), text: joinInput)
            .flxPlainTextField().flxSetFont(flxFont(12, .regular, .monospaced)).flxFg(palette.textPrimary)
            .ltrTechnicalField().flxPad(.horizontal, 11).flxFrame(height: 36)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
            .onSubmit(submitJoinPairing)

        FlxHStack(spacing: 8) {
            CraftBorderedButton(title: localeStore.ui("pair.paste_clipboard"), systemImage: "doc.on.clipboard", height: 28, horizontalPadding: 10, palette: palette, action: pasteFromClipboard)
            CraftBorderedButton(title: localeStore.ui("add.choose_qr_image"), systemImage: "photo", height: 28, horizontalPadding: 10, palette: palette, action: chooseQrImageFile)
            CraftBorderedButton(title: localeStore.ui("add.scan_camera"), systemImage: "qrcode.viewfinder", height: 28, horizontalPadding: 10, palette: palette) {
                isCameraPresented.wrappedValue = true
            }
            Spacer()
        }

        if let verified = viewModel.lastPairInspectResult {
            FlxVStack(alignment: .leading, spacing: 4) {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusGreen, size: 6)
                    flxText(
                        verified.neverExpires == true
                            ? localeStore.ui("pair.join_verified_permanent")
                            : localeStore.ui("pair.join_verified", params: ["secs": "\(verified.expiresInSecs)"]),
                        12, .medium, palette.statusGreen
                    )
                }
                if !verified.relayUrl.isEmpty {
                    flxText(localeStore.ui("pair.join_relay_info", params: ["relay": verified.relayUrl]), 11, .regular, palette.textSecondary, .monospaced)
                        .flxLineLimit(1, trunc: .middle).ltrTechnicalField()
                }
            }
            .flxPad(10).flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            .craftElevatedCard(palette: palette, cornerRadius: 9)
        } else if let err = viewModel.pairJoinError, !err.isEmpty {
            FlxHStack(spacing: 6) {
                CraftStatusDot(color: palette.statusRed, size: 5.5)
                flxText(err, 11.5, .regular, palette.statusRed).flxFixed(horizontal: false, vertical: true)
            }
        } else if let note = localNotice.wrappedValue, !note.isEmpty {
            FlxHStack(spacing: 6) {
                CraftStatusDot(color: isLocalNoticeError.wrappedValue ? palette.statusRed : palette.statusGreen, size: 5.5)
                flxText(note, 11.5, .regular, isLocalNoticeError.wrappedValue ? palette.statusRed : palette.textSecondary)
            }
        }

        FlxHStack(spacing: 8) {
            Spacer()
            CraftBorderedButton(title: localeStore.ui("add.cancel"), height: 30, horizontalPadding: 14, palette: palette, action: onCancel)
                .keyboardShortcut(.cancelAction)
            CraftPrimaryButton(
                title: localeStore.ui(viewModel.isJoiningPair ? "pair.joining" : "pair.join_btn"),
                height: 30, horizontalPadding: 16, fontSize: 12, palette: palette,
                disabled: viewModel.isJoiningPair || joinInput.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                action: submitJoinPairing
            )
            .keyboardShortcut(.defaultAction)
        }
        .flxPad(.top, 4)
    }
}
