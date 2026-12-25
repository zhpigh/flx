// SPDX-License-Identifier: Apache-2.0

import AppKit
import CoreImage
import FlxClientCore
import SwiftUI

/// Tab 1 (`添加设备`), Tab 2 (`分享链接`), and in-modal QR scanner bodies for `PairDeviceSheetView`.
@MainActor
enum PairDeviceTabsUI {
    @inline(never)
    static func connectTabBody(
        viewModel: AppViewModel,
        joinInput: Binding<String>,
        localNotice: String?,
        isLocalNoticeError: Bool,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onClear: @escaping () -> Void,
        onPaste: @escaping () -> Void,
        onPickImage: @escaping () -> Void,
        onOpenScan: @escaping () -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let trimmed = _flxTrim(joinInput.wrappedValue)
        let match = FlxPairInputClassifier.detect(joinInput.wrappedValue)
        let editorCore = AnyView(
            TextEditor(text: joinInput)
                .font(.system(size: 12, design: .monospaced))
                .scrollContentBackground(.hidden)
        )
        .flxFg(p.textPrimary)
        .flxPad(EdgeInsets(top: 7, leading: 6, bottom: 6, trailing: 26))
        .flxFlexFrame(minHeight: 62, maxHeight: 112)
        var zLayers: [AnyView] = [editorCore]
        if joinInput.wrappedValue.isEmpty {
            zLayers.append(
                AnyView(p.m(L("输入配对链接、配对短码，或局域网 IP…"), _fs(22, 0, 23))
                    .flxPad(EdgeInsets(top: 9, leading: 11, bottom: 0, trailing: 0))
                    .allowsHitTesting(false))
            )
        }
        if !trimmed.isEmpty {
            zLayers.append(
                flxH2(0, flxSpacer(),
                    _flxPlainBtn(
                        flxActionIcon(.closeX, size: 11, color: p.textSecondary)
                            .flxFrame(width: 20, height: 20).craftBg(p.rowHoverFill, radius: 5),
                        action: onClear
                    )
                    .flxHelp(L("清空")).flxPad(EdgeInsets(top: 6, leading: 0, bottom: 0, trailing: 6))
                )
            )
        }
        let inputBox = flxZList(alignment: .topLeading, zLayers)
            .craftBoxSurface(fill: p.inputFill, border: p.borderStrong, radius: 8, lineWidth: 0.5)

        let actionRow = flxH3(8,
            flxH3(7,
                miniActionBtn(.clipboard, L("粘贴"), p, action: onPaste),
                miniActionBtn(.image, L("图片"), p, action: onPickImage),
                miniActionBtn(.qrScan, L("扫码"), p, action: onOpenScan)
            ),
            flxSpacer(4),
            match.map { m in
                flxH2(4, CraftStatusDot(color: p.statusGreen, size: 5.5), p.t(L(m.labelZh), _fs(22, 1, 28)))
            } ?? AnyView(EmptyView())
        )

        var rows: [AnyView] = [inputBox, actionRow]
        if let err = viewModel.pairJoinError, !err.isEmpty {
            rows.append(flxH2(6, CraftStatusDot(color: p.statusRed, size: 5.5), p.t(err, _fs(22, 0, 30, 2))))
        } else if let note = localNotice, !note.isEmpty {
            rows.append(flxH2(6, CraftStatusDot(color: isLocalNoticeError ? p.statusRed : p.statusGreen, size: 5.5), p.t(note, _fs(22, 0, isLocalNoticeError ? 30 : 22, 2))))
        }
        return flxVL(9, rows)
    }

    @inline(never)
    static func shareTabBody(
        viewModel: AppViewModel,
        lanIdStr: String,
        lanNameStr: String,
        lanCidrStr: String,
        desensitizedLink maskedLink: String,
        copiedKind: Int,
        showAdvancedRelay: Bool,
        onCopied: @escaping (Int) -> Void,
        onToggleRelay: @escaping () -> Void,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onCopySecret: @escaping (String) -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let circles = viewModel.wave3031.circles
        let lanEntries: [V1PopEntry] = circles.isEmpty
            ? [.item(title: L("默认局域网"), count: "100.64.1.0/24", selected: true, showCheck: true) { viewModel.v1State.nearbyState.targetLanId = "personal" }]
            : circles.map { c in
                let label = c.isPersonal ? L("默认局域网") : c.displayName
                return .item(title: label, count: c.subnetCidr, selected: c.circleId == lanIdStr, showCheck: true) {
                    viewModel.v1State.nearbyState.targetLanId = c.circleId
                    viewModel.v1State.notifyChange()
                }
            }
        let lanBar = flxH3(8,
            flxH2(6,
                p.t(L("目标局域网"), _fs(22, 0, 22)),
                p.n(lanCidrStr, _fs(20, 0, 23)).flxPadH(6).flxFrame(height: 18).flxBg(p, 10, 4).ltrTechnicalField()
            ),
            flxSpacer(4),
            v1PopMenuButton(entries: lanEntries, palette: p, minWidth: 180, accessibilityLabel: lanNameStr) { isOpen in
                flxH2(5,
                    p.t(lanNameStr, _fs(22, 1, 21, 1)),
                    flxActionIcon(isOpen ? .chevDown : .chevRight, size: 11, color: p.textSecondary)
                )
                .flxPadH(9).flxFrame(height: 26)
                .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 6, lineWidth: 0.5)
            }
        )
        .flxPad(10, 7)
        .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 8, lineWidth: 0.5)

        let credBlock: AnyView
        if let session = viewModel.activePairSession {
            let shortCode: String = {
                if let code = session.shortCode, !code.isEmpty { return code }
                return AppViewModel.formatShortPairingCode(from: session.routingTag)
            }()
            let qrView: AnyView = renderQrImage(payload: session.effectiveQrPayload).map { img in
                AnyView(Image(nsImage: img).interpolation(.none).resizable().scaledToFit())
                    .flxFrame(width: 126, height: 126).flxPad(8, 8)
                    .craftBoxSurface(fill: .white, border: p.cardBorder, radius: 11, lineWidth: 0.5)
            } ?? AnyView(EmptyView())

            let rightCol = flxV3(8,
                embeddedCopyField(
                    label: L("配对链接"),
                    help: L("另一台设备扫码或粘贴后，在本机确认即可加入"),
                    value: maskedLink.isEmpty ? desensitizedLink(session.effectivePairLink, lanId: lanIdStr) : maskedLink,
                    copied: copiedKind == 1, palette: p
                ) {
                    onCopySecret(session.effectivePairLink)
                    onCopied(1)
                    viewModel.showToast(L("已复制配对链接"), tone: .info, logToRuntime: false)
                },
                embeddedCopyField(
                    label: L("配对短码"),
                    help: L("输入配对链接、配对短码，或局域网 IP…"),
                    value: shortCode,
                    copied: copiedKind == 2, palette: p, bold: true
                ) {
                    onCopySecret(shortCode)
                    onCopied(2)
                    viewModel.showToast(L("已复制配对短码"), tone: .info, logToRuntime: false)
                },
                p.t(L("另一台设备扫码或粘贴后，在本机确认即可加入"), _fs(21, 0, 23, 2))
            ).flxFillWLead()
            credBlock = flxHList(alignment: .top, spacing: 14, [qrView, rightCol])
        } else {
            credBlock = flxH2(8,
                V1SharedUI.monochromeSpinner(size: 14, color: p.textSecondary),
                p.t(viewModel.pairError ?? L("重新生成"), _fs(22, 0, viewModel.pairError != nil ? 30 : 22))
            ).flxFlexFrame(maxWidth: .infinity).flxPad(.vertical, 28)
        }

        let relayBind = Binding<String>(get: { viewModel.pairRelayInput }, set: { viewModel.pairRelayInput = $0 })
        var relayRows: [AnyView] = [
            _flxPlainBtn(
                flxH2(5,
                    flxActionIcon(showAdvancedRelay ? .chevDown : .chevRight, size: 11, color: p.textSecondary),
                    p.t(L("高级：自定义中继"), _fs(22, 0, 22))
                ),
                action: onToggleRelay
            )
        ]
        if showAdvancedRelay {
            relayRows.append(
                flxV2(5,
                    p.t(L("自定义中继服务器（默认零 VPS 自动中继，无需填写）"), _fs(21, 0, 22, 2)),
                    flxTextField("relay.flx.example:443", text: relayBind, size: 11.5, design: .monospaced, color: p.textPrimary)
                        .flxPad(9, 6).craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 7, lineWidth: 0.5).ltrTechnicalField()
                )
                .flxPad(11, 10)
                .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 8, lineWidth: 0.5)
            )
        }
        return flxV3(10, lanBar, credBlock, flxVL(6, relayRows))
    }

    @inline(never)
    static func qrScannerBody(
        scannedPayload: String?,
        qrScanMode: String,
        onScanMode: @escaping (String) -> Void,
        onScanned: @escaping (String) -> Void,
        lanIdStr: String,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onPickImage: @escaping () -> Void,
        onCancelScan: @escaping () -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        if let payload = scannedPayload {
            let match = FlxPairInputClassifier.detect(payload)
            return flxVC3(10,
                flxActionIcon(.check, size: 18, color: p.statusGreen)
                    .flxFrame(width: 40, height: 40)
                    .craftBg(p.statusGreen.opacity(0.14), radius: 20),
                flxVC2(3,
                    p.t(L("已识别配对二维码"), _fs(27, 2, 21)),
                    p.t(L("确认配对后，请在对方设备上点一次允许"), _fs(22, 0, 22))
                ),
                flxH2(10,
                    flxActionIcon(.devDesktop, size: 15, color: p.textSecondary)
                        .flxFrame(width: 32, height: 32)
                        .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 8, lineWidth: 0.5),
                    flxV2(2,
                        p.t(L(match?.labelZh ?? "配对凭证"), _fs(25, 2, 21)),
                        p.m(desensitizedLink(payload, lanId: lanIdStr), _fs(21, 0, 23, 1)).ltrTechnicalField()
                    ).flxFillWLead()
                ).flxPad(12, 10).craftElevatedCard(palette: p, cornerRadius: 10)
            ).flxFlexFrame(maxWidth: .infinity).flxPad(.vertical, 10)
        }
        let seg = flxSegmented(
            labels: [L("摄像头扫码"), L("框选屏幕二维码")],
            selected: qrScanMode == "screen" ? 1 : 0,
            palette: p, compact: true
        ) { idx in onScanMode(idx == 1 ? "screen" : "camera") }
        let stage: AnyView = qrScanMode == "screen"
            ? flxVC3(10,
                flxActionIcon(.qrScan, size: 20, color: p.textPrimary)
                    .flxFrame(width: 40, height: 40)
                    .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 10, lineWidth: 0.5),
                p.t(L("选择图片"), _fs(24, 1, 21)),
                p.pb(L("选择图片"), nil, _bf(28, 12, 22, false, false), onPickImage)
            ).flxFlexFrame(maxWidth: .infinity).flxFrame(height: 204)
                .craftBoxSurface(fill: p.inputFill, border: p.borderStrong, radius: 10, lineWidth: 0.5)
            : AnyView(QrCameraCaptureView(
                palette: p, localeStore: localeStore,
                onDetected: onScanned,
                onCancel: onCancelScan
            )).flxFrame(height: 220).flxClip()
        return flxV3(10, seg, stage, p.t(L("将另一台设备的配对二维码对准取景框"), _fs(22, 0, 22)).flxTextAlign(.center).flxFlexFrame(maxWidth: .infinity))
    }

    @inline(never)
    static func pairCtaButtons(
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        height: CGFloat = 29,
        onAdd: @escaping () -> Void,
        onShare: @escaping () -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        return flxH2(8,
            _flxPlainBtn(
                flxH2(5, flxActionIcon(.plus, size: 12, color: p.textOnAccent), flxText(L("添加设备"), 11.5, .medium, p.textOnAccent))
                    .flxPadH(11).flxFrame(height: height).craftBg(p.accent, radius: 7),
                action: onAdd
            ),
            _flxPlainBtn(
                flxH2(5, flxActionIcon(.share, size: 12, color: p.textPrimary), flxText(L("分享链接"), 11.5, .medium, p.textPrimary))
                    .flxPadH(11).flxFrame(height: height).craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 7, lineWidth: 0.5),
                action: onShare
            )
        )
    }

    @inline(never)
    static func miniActionBtn(_ icon: FlxActionIconKind, _ title: String, _ p: FlxCraftPalette, action: @escaping () -> Void) -> AnyView {
        _flxPlainBtn(
            flxH2(5, flxActionIcon(icon, size: 12.5, color: p.textSecondary), p.t(title, _fs(23, 0, 21)))
                .flxPadH(9).flxFrame(height: 27)
                .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 7, lineWidth: 0.5),
            action: action
        )
    }

    static func desensitizedLink(_ raw: String, lanId: String) -> String {
        guard let qIdx = raw.firstIndex(of: "?") else { return raw.count > 22 ? "\(raw.prefix(22))••••••" : raw }
        return "\(String(raw[..<qIdx]))?lan=\(lanId)&token=••••••"
    }

    @inline(never)
    private static func embeddedCopyField(
        label: String, help: String, value: String, copied: Bool, palette p: FlxCraftPalette, bold: Bool = false, onCopy: @escaping () -> Void
    ) -> AnyView {
        flxV2(4,
            flxH2(4,
                p.t(label, _fs(22, 0, 22)),
                flxActionIcon(.helpCircle, size: 11.5, color: p.textTertiary).flxHelp(help)
            ),
            flxH2(6,
                p.m(value, _fs(bold ? 23 : 22, bold ? 1 : 0, 21, 1)).ltrTechnicalField().flxFillWLead(),
                _flxPlainBtn(
                    flxActionIcon(copied ? .check : .copy, size: 12.5, color: copied ? p.statusGreen : p.textSecondary)
                        .flxFrame(width: 24, height: 24),
                    action: onCopy
                )
            ).flxPadH(8).flxFrame(height: 30)
                .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 7, lineWidth: 0.5)
        )
    }

    private static let ciContext = CIContext(options: [.useSoftwareRenderer: true, .cacheIntermediates: false])
    private static func renderQrImage(payload: String) -> NSImage? {
        guard let data = payload.data(using: .utf8), let filter = CIFilter(name: "CIQRCodeGenerator") else { return nil }
        filter.setValue(data, forKey: "inputMessage"); filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 6, y: 6))
        guard let cgImage = ciContext.createCGImage(scaled, from: scaled.extent) else { return nil }
        return NSImage(cgImage: cgImage, size: NSSize(width: scaled.extent.width, height: scaled.extent.height))
    }
}
