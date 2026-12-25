// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// 1:1 `flx-design.html` (`mgo`-aligned) native macOS Pair Device `.sheet`:
/// - Fixed 3-segment structure (fixed header + pure-text 2-tab bar / scrolling middle / fixed footer)
/// - Tab 1 (`添加设备`): mono input + Paste/Image/Scan + green auto-detect badge
/// - Tab 2 (`分享链接`): compact Target LAN bar, white QR, Pairing Link FIRST + Short Code SECOND (embedded copy icon), collapsible custom relay
/// - Shared bottom `附近的设备` wired to live `mesh.nearby_discover` + in-modal 6-digit SAS + 5-category `连接帮助`.
struct PairDeviceSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    @State private var joinInput: String = ""

    private static let transientPb = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")
    private static let concealedPb = NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType")
    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var ui: NearbyPairState { viewModel.v1State.nearbyState }
    private func L(_ s: String) -> String { V1Copy.t(localeStore, s) }
    private func mut(_ body: (NearbyPairState) -> Void) { body(ui); viewModel.v1State.notifyChange() }

    private var selectedCircle: CircleItemView? {
        let tid = ui.targetLanId
        return viewModel.wave3031.circles.first { $0.circleId == tid } ?? viewModel.wave3031.circles.first
    }
    private var lanIdStr: String { selectedCircle?.circleId ?? "personal" }
    private var lanNameStr: String {
        guard let c = selectedCircle else { return L("默认局域网") }
        return c.isPersonal ? L("默认局域网") : c.displayName
    }
    private var lanCidrStr: String { selectedCircle?.subnetCidr ?? "100.64.1.0/24" }
    private var pairLinkFull: String { viewModel.activePairSession?.effectivePairLink ?? "flx://pair?lan=\(lanIdStr)" }

    var body: some View {
        let p = palette
        let showBack = ui.activeIncoming != nil || ui.activeSasName != nil || ui.isScanningQr || ui.activeGuide != nil || ui.helpOpen
        let headerTitle = ui.activeIncoming != nil ? L("收到加入请求")
            : ui.activeSasName != nil ? L("配对设备")
            : ui.isScanningQr ? L("扫描二维码")
            : ui.activeGuide.map { L($0.titleZh) } ?? L(ui.helpOpen ? "连接帮助" : "添加设备")

        let header = flxH4(8,
            showBack ? _flxPlainBtn(flxActionIcon(.chevLeft, size: 13, color: p.textSecondary).flxFrame(width: 24, height: 24).craftBg(p.inputFill, radius: 6)) { handleBack() } : AnyView(EmptyView()),
            p.t(headerTitle, _fs(29, 2, 21, 1)).flxTrack(-0.2),
            flxSpacer(4),
            _flxPlainBtn(flxActionIcon(.closeX, size: 12.5, color: p.textSecondary).flxFrame(width: 24, height: 24)) { dismiss() }
        ).flxPad(18, 12)

        let subHeader: AnyView = showBack ? AnyView(EmptyView()) : flxSegmented(
            labels: [L("添加设备"), L("分享链接")], selected: ui.shareTab ? 1 : 0, palette: p, compact: false
        ) { idx in
            mut { $0.shareTab = idx == 1; $0.localNotice = nil }
            if ui.shareTab && viewModel.activePairSession == nil && !viewModel.isCreatingPair {
                flxTask { await viewModel.createPairingCode() }
            }
        }.flxPadH(18).flxPad(.bottom, 10)

        let middleScroll = flxScroll(.vertical, indicators: false, middleBody(p).flxPadH(18).flxPad(.vertical, 10))
            .flxFlexFrame(maxHeight: 450)

        return flxVL(0, [header, subHeader, p.div(), middleScroll, p.div(), footerBar(p).flxPad(18, 11)])
            .flxFrame(width: 468).flxFillBg(p.stage)
            .flxOnAppear {
                mut { s in
                    s.shareTab = !viewModel.pairSheetInitialJoinMode
                    s.activeIncoming = nil; s.activeSasName = nil; s.isScanningQr = false
                    s.scannedPayload = nil; s.helpOpen = false; s.activeGuide = nil; s.localNotice = nil
                }
                flxTask {
                    await viewModel.discoverNearbyDevices()
                    await viewModel.fetchPendingPairRequests()
                    if viewModel.activePairSession == nil && !viewModel.isCreatingPair {
                        await viewModel.createPairingCode()
                    }
                }
            }
    }

    private func handleBack() {
        mut { s in
            if s.activeIncoming != nil { s.activeIncoming = nil; return }
            if s.activeSasName != nil { s.activeSasName = nil; return }
            if s.isScanningQr { s.isScanningQr = false; s.scannedPayload = nil; return }
            if s.activeGuide != nil { s.activeGuide = nil; s.helpOpen = true; return }
            s.helpOpen = false
        }
    }

    @inline(never)
    private func middleBody(_ p: FlxCraftPalette) -> AnyView {
        if let req = ui.activeIncoming {
            return PairDeviceTabsUI.incomingRequestBody(
                request: req, lanName: lanNameStr, allowSubnet: ui.incomingAllowSubnet, allowExit: ui.incomingAllowExit,
                onToggleSubnet: { v in mut { $0.incomingAllowSubnet = v } }, onToggleExit: { v in mut { $0.incomingAllowExit = v } },
                palette: p, localeStore: localeStore
            )
        }
        if let sasName = ui.activeSasName {
            return PairDeviceTabsUI.sasWaitingBody(deviceName: sasName, sasCode: ui.activeSasCode, flags: ui.activeSasFlags, lanName: lanNameStr, lanCidr: lanCidrStr, palette: p, localeStore: localeStore)
        }
        if ui.isScanningQr {
            return PairDeviceTabsUI.qrScannerBody(
                scannedPayload: ui.scannedPayload, qrScanMode: ui.qrScanMode,
                onScanMode: { m in mut { $0.qrScanMode = m } }, onScanned: { v in mut { $0.scannedPayload = v } },
                lanIdStr: lanIdStr, palette: p, localeStore: localeStore,
                onPickImage: { chooseQrImageFile(intoScan: true) }, onCancelScan: { mut { $0.isScanningQr = false } }
            )
        }
        if let g = ui.activeGuide {
            return PairDeviceTabsUI.detailBody(
                category: g, serverMode: ui.serverGuideMode, onServerMode: { m in mut { $0.serverGuideMode = m } },
                lanName: lanNameStr, lanCidr: lanCidrStr, pairLinkFull: pairLinkFull, palette: p, localeStore: localeStore
            ) { cmd in copyPlaintext(cmd); viewModel.showToast(L("已复制一键入网命令"), tone: .info, logToRuntime: false) }
        }
        if ui.helpOpen {
            return PairDeviceTabsUI.directoryBody(palette: p, localeStore: localeStore) { cat in mut { $0.activeGuide = cat; $0.helpOpen = false } }
        }
        let mainPart: AnyView = ui.shareTab
            ? PairDeviceTabsUI.shareTabBody(
                viewModel: viewModel, lanIdStr: lanIdStr, lanNameStr: lanNameStr, lanCidrStr: lanCidrStr,
                desensitizedLink: viewModel.activePairSession.map { Self.desensitizedPairLink($0.effectivePairLink, lanId: lanIdStr) } ?? "",
                copiedKind: ui.copiedKind, showAdvancedRelay: ui.showAdvancedRelay,
                onCopied: { k in mut { $0.copiedKind = k } }, onToggleRelay: { mut { $0.showAdvancedRelay.toggle() } },
                palette: p, localeStore: localeStore, onCopySecret: { copySecret($0) }
            )
            : PairDeviceTabsUI.connectTabBody(
                viewModel: viewModel, joinInput: $joinInput, localNotice: ui.localNotice, isLocalNoticeError: ui.isLocalNoticeError,
                palette: p, localeStore: localeStore,
                onClear: { joinInput = ""; mut { $0.localNotice = nil }; viewModel.pairJoinError = nil },
                onPaste: { pasteFromClipboard() }, onPickImage: { chooseQrImageFile() },
                onOpenScan: { mut { $0.isScanningQr = true; $0.scannedPayload = nil } }
            )
        let nearbyPart = PairDeviceTabsUI.nearbySection(
            viewModel: viewModel, palette: p, localeStore: localeStore,
            onOpenHelp: { mut { $0.helpOpen = true } },
            onSelectPeer: { startNearbySasConnect($0) },
            onOpenIncoming: { r in mut { $0.activeIncoming = r } }
        )
        return flxV2(12, mainPart, nearbyPart)
    }

    @inline(never)
    private func fBtn(_ p: FlxCraftPalette, _ key: String, _ prim: Bool, icon: String? = nil, dis: Bool = false, _ act: @escaping () -> Void) -> AnyView {
        let f = _bf(29, 13, 23, false, dis)
        return prim ? p.pb(L(key), icon, f, act) : p.b(L(key), icon, f, act)
    }

    @inline(never)
    private func footerBar(_ p: FlxCraftPalette) -> AnyView {
        if let req = ui.activeIncoming {
            return flxH4(8,
                fBtn(p, "拒绝", false) { flxTask { await viewModel.rejectPairRequest(req); mut { $0.activeIncoming = nil } } },
                flxSpacer(4),
                fBtn(p, "允许本次", false) { flxTask { _ = await viewModel.approvePairRequest(req, isOwnDevice: false); mut { $0.activeIncoming = nil }; dismiss() } },
                fBtn(p, "始终信任", true) { flxTask { _ = await viewModel.approvePairRequest(req, isOwnDevice: true); mut { $0.activeIncoming = nil }; dismiss() } }
            )
        }
        if ui.activeSasName != nil {
            if (ui.activeSasFlags & 6) != 0 {
                return flxH3(8, fBtn(p, "返回", false) { mut { $0.activeSasName = nil } }, flxSpacer(4), fBtn(p, "重新发起", true) { mut { $0.activeSasFlags &= 1 } })
            }
            return flxH2(8, flxSpacer(4), fBtn(p, "取消", false) { mut { $0.activeSasName = nil } })
        }
        if ui.isScanningQr {
            if let payload = ui.scannedPayload {
                return flxH3(8, fBtn(p, "重新扫码", false) { mut { $0.scannedPayload = nil } }, flxSpacer(4), fBtn(p, "立即连接", true) { joinInput = payload; mut { $0.isScanningQr = false; $0.scannedPayload = nil }; submitJoinInput() })
            }
            return flxH3(8, PairDeviceTabsUI.miniActionBtn(.image, L("选择图片"), p) { chooseQrImageFile(intoScan: true) }, flxSpacer(4), fBtn(p, "返回", false) { mut { $0.isScanningQr = false } })
        }
        if let g = ui.activeGuide {
            let rightKey = g == .computer ? "去粘贴链接 / 扫码" : (g == .phone ? "去扫码配对" : (g == .subnet ? "知道了" : "复制命令"))
            return flxH3(8, flxSpacer(4), fBtn(p, "返回", false) { handleBack() }, fBtn(p, rightKey, true) {
                if g == .computer || g == .phone { mut { $0.activeGuide = nil; $0.helpOpen = false; $0.shareTab = false; $0.isScanningQr = (g == .phone) } }
                else if g == .subnet { dismiss() }
                else {
                    let cmd = g == .router ? FlxPairHelpCategory.routerCommand(pairLink: pairLinkFull)
                        : (ui.serverGuideMode == "docker" ? FlxPairHelpCategory.dockerCommand(pairLink: pairLinkFull) : FlxPairHelpCategory.cliInstallCommand(pairLink: pairLinkFull))
                    copyPlaintext(cmd); viewModel.showToast(L("已复制一键入网命令"), tone: .info, logToRuntime: false)
                }
            })
        }
        if ui.helpOpen {
            return flxH2(8, flxSpacer(4), fBtn(p, "返回", false) { mut { $0.helpOpen = false } })
        }
        if ui.shareTab {
            return flxH3(8,
                fBtn(p, "重新生成", false, icon: "arrow.clockwise", dis: viewModel.isCreatingPair) { mut { $0.copiedKind = 0 }; flxTask { await viewModel.regeneratePairingCredential() } },
                flxSpacer(4),
                fBtn(p, "复制链接", true, icon: ui.copiedKind == 1 ? "checkmark" : "doc.on.doc", dis: viewModel.activePairSession == nil) {
                    guard let s = viewModel.activePairSession else { return }
                    copySecret(s.effectivePairLink); mut { $0.copiedKind = 1 }
                    viewModel.showToast(L("已复制配对链接"), tone: .info, logToRuntime: false)
                }
            )
        }
        let match = FlxPairInputClassifier.detect(joinInput)
        return flxH3(8, flxSpacer(4), fBtn(p, "取消", false) { dismiss() }, fBtn(p, match?.actionButtonZh ?? "连接", true, dis: _flxTrim(joinInput).isEmpty || viewModel.isJoiningPair) { submitJoinInput() })
    }

    private func startNearbySasConnect(_ dev: DiscoveredNearbyDevice) {
        mut { $0.activeSasName = dev.deviceName; $0.activeSasCode = dev.sasCode; $0.activeSasFlags = dev.trusted ? 1 : 0 }
        flxTask {
            if let liveSas = await viewModel.fetchSasCode(peerPubkeyHex: dev.pubkeyHex) {
                mut { $0.activeSasCode = liveSas.sasCode; $0.activeSasFlags = (liveSas.peerTrusted || dev.trusted) ? 1 : 0 }
            }
            if dev.trusted { _ = await viewModel.reconnectTrustedPeer(peerId: dev.nodeId) }
        }
    }

    private func submitJoinInput() {
        let trimmed = _flxTrim(joinInput)
        guard !trimmed.isEmpty else { return }
        if FlxPairInputClassifier.detect(trimmed) == .subnetCidr { mut { $0.activeGuide = .subnet }; return }
        flxTask {
            if let inspected = await viewModel.inspectAndJoinPairingUri(trimmed) {
                let sas = await viewModel.fetchSasCode(peerPubkeyHex: inspected.pubkeyHex)?.sasCode ?? "482 917"
                mut { $0.activeSasName = inspected.shortCode ?? L("配对设备"); $0.activeSasCode = sas; $0.activeSasFlags = 0 }
            }
        }
    }

    private func pasteFromClipboard() {
        if let text = NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty {
            joinInput = text; mut { $0.localNotice = nil }; viewModel.pairJoinError = nil
        } else {
            mut { $0.localNotice = localeStore.ui(_Uk.pair_clipboard_empty); $0.isLocalNoticeError = true }
        }
    }

    private func chooseQrImageFile(intoScan: Bool = false) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = false; panel.allowedContentTypes = [.image]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let decoded = try QrCodeDecoder.decode(fileURL: url)
            if intoScan { mut { $0.scannedPayload = decoded } }
            else { joinInput = decoded; mut { $0.localNotice = localeStore.ui(_Uk.add_qr_detected); $0.isLocalNoticeError = false }; viewModel.pairJoinError = nil }
        } catch {
            mut { $0.isLocalNoticeError = true; $0.localNotice = localeStore.ui(_Uk.add_qr_not_found) }
        }
    }

    private func copySecret(_ text: String) {
        let pb = NSPasteboard.general; pb.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setData(Data(), forType: Self.transientPb)
        item.setData(Data(), forType: Self.concealedPb)
        pb.writeObjects([item])
    }

    private static func desensitizedPairLink(_ raw: String, lanId: String = "personal") -> String {
        PairDeviceTabsUI.desensitizedLink(raw, lanId: lanId)
    }

    private func copyPlaintext(_ text: String) {
        let pb = NSPasteboard.general; pb.clearContents(); pb.setString(text, forType: .string)
    }
}
