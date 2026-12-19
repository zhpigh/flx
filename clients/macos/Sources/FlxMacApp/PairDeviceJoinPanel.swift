// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Mode B ("Enter Code") panel for `PairDeviceSheetView`.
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
        let trimmed = _flxTrim(joinInput.wrappedValue)
        guard !trimmed.isEmpty, !viewModel.isJoiningPair else { return }
        localNotice.wrappedValue = nil
        flxTask { _ = await viewModel.inspectAndJoinPairingUri(trimmed) }
    }
    let pasteFromClipboard: () -> Void = {
        if let text = NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
            joinInput.wrappedValue = text; localNotice.wrappedValue = nil; viewModel.pairJoinError = nil
        } else {
            localNotice.wrappedValue = localeStore.ui(_Uk.pair_clipboard_empty); isLocalNoticeError.wrappedValue = true
        }
    }
    let chooseQrImageFile: () -> Void = {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = false; panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            joinInput.wrappedValue = try QrCodeDecoder.decode(fileURL: url)
            localNotice.wrappedValue = localeStore.ui(_Uk.add_qr_detected); isLocalNoticeError.wrappedValue = false; viewModel.pairJoinError = nil
        } catch let err as QrCodeDecoder.DecodeError {
            isLocalNoticeError.wrappedValue = true
            localNotice.wrappedValue = localeStore.ui(err == .imageTooLarge ? "add.qr_too_large" : (err == .unsupportedFormat ? "add.qr_unsupported_file" : "add.qr_not_found"))
        } catch {
            isLocalNoticeError.wrappedValue = true; localNotice.wrappedValue = localeStore.ui(_Uk.add_qr_not_found)
        }
    }

    var rows: [AnyView] = [
        palette.u(localeStore, _Uk.pair_join_hint, _fs(24, 0, 22, 2)),
        flxTextField(localeStore.ui(_Uk.pair_join_placeholder), text: joinInput, size: 12, design: .monospaced, color: palette.textPrimary, onSubmit: submitJoinPairing)
            .ltrTechnicalField().flxPadH(11).flxFrame(height: 36)
            .flxBox(palette, 3, 5, 8),
        flxH4(8, CraftBorderedButton(title: localeStore.ui(_Uk.pair_paste_clipboard), systemImage: "doc.on.clipboard", height: 28, horizontalPadding: 10, palette: palette, action: pasteFromClipboard), CraftBorderedButton(title: localeStore.ui(_Uk.add_choose_qr_image), systemImage: "photo", height: 28, horizontalPadding: 10, palette: palette, action: chooseQrImageFile), palette.ub(localeStore, _Uk.add_scan_camera, "qrcode.viewfinder", _bf(28, 10, 24, false, false)) { isCameraPresented.wrappedValue = true }, flxSpacer())
    ]
    if let verified = viewModel.lastPairInspectResult {
        var vItems: [AnyView] = [
            flxH2(6, palette.dot(28), palette.t(verified.neverExpires == true ? localeStore.ui(_Uk.pair_join_verified_permanent) : localeStore.ui(_Uk.pair_join_verified, "secs", "\(verified.expiresInSecs)"), _fs(24, 1, 28)))
        ]
        if !verified.relayUrl.isEmpty {
            vItems.append(palette.m(localeStore.ui(_Uk.pair_join_relay_info, "relay", verified.relayUrl), _fs(22, 0, 22)).flxLineLimit(1, trunc: .middle).ltrTechnicalField())
        }
        rows.append(flxVL(4, vItems).flxPad(10).flxFillWLead().craftElevatedCard(palette: palette, cornerRadius: 9))
    } else if let err = viewModel.pairJoinError, !err.isEmpty {
        rows.append(flxH2(6, palette.dot(30, 5.5), palette.t(err, _fs(23, 0, 30, 2))))
    } else if let note = localNotice.wrappedValue, !note.isEmpty {
        let isErr = isLocalNoticeError.wrappedValue
        rows.append(flxH2(6, CraftStatusDot(color: isErr ? palette.statusRed : palette.statusGreen, size: 5.5), flxText(note, 11.5, .regular, isErr ? palette.statusRed : palette.textSecondary)))
    }
    rows.append(flxH3(8, flxSpacer(), AnyView(CraftBorderedButton(title: localeStore.ui(_Uk.add_cancel), height: 30, horizontalPadding: 14, palette: palette, action: onCancel).keyboardShortcut(.cancelAction)), AnyView(CraftPrimaryButton(
            title: localeStore.ui(viewModel.isJoiningPair ? "pair.joining" : "pair.join_btn"),
            height: 30, horizontalPadding: 16, fontSize: 12, palette: palette,
            disabled: viewModel.isJoiningPair || _flxTrim(joinInput.wrappedValue).isEmpty,
            action: submitJoinPairing
        ).keyboardShortcut(.defaultAction))).flxPad(.top, 4))
    return flxVL(12, rows)
}
