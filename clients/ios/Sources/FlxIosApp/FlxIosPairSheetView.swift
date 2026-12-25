// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// 1:1 `flx-design.html` (`mgo`-aligned) iOS / iPadOS Add Device / Share Link modal sheet:
/// - Pure-text top 2-tab bar (`添加设备` | `分享链接`, ZERO icons inside modal segment)
/// - Tab 1: mono input + inline clear + Paste/Image/Scan + green auto-detect badge
/// - Tab 2: 2-line Target LAN bar, Pairing Link FIRST + Short Code SECOND (embedded copy icon), collapsible custom relay
/// - Shared bottom `附近的设备` strictly capped at `116pt` (2.5 rows), 6-digit SAS, 5-category `连接帮助`.
public struct FlxIosPairSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    private let palette: FlxIosPalette
    private let initialShareTab: Bool
    private let onOpenSelfSubnetEdit: (() -> Void)?

    @State private var selectedTab: Int = 0
    @State private var inputText: String = ""
    @State private var showRelay: Bool = false
    @State private var relayUrl: String = ""
    @State private var lanMenuOpen: Bool = false
    @State private var scanningNearby: Bool = false
    @State private var nearbyDevices: [FlxNearbyLanDevice] = []
    @State private var isScanningQr: Bool = false
    @State private var torchOn: Bool = false
    @State private var scannedCode: String?
    @State private var helpOpen: Bool = false
    @State private var activeGuide: FlxIosPairHelpCategory?
    @State private var serverGuideMode: String = "linux"
    @State private var sasDeviceName: String?
    @State private var sasCode: String = "482 917"
    @State private var sasTrusted: Bool = false
    @State private var toastMsg: String?

    public init(
        viewModel: FlxIosViewModel,
        wave3031Store: FlxIosWave3031Store,
        palette: FlxIosPalette,
        initialShareTab: Bool = false,
        onOpenSelfSubnetEdit: (() -> Void)? = nil
    ) {
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.palette = palette
        self.initialShareTab = initialShareTab
        self.onOpenSelfSubnetEdit = onOpenSelfSubnetEdit
    }

    private var hasSubView: Bool { isScanningQr || helpOpen || activeGuide != nil || sasDeviceName != nil }
    private var pairLinkFull: String { viewModel.pairSession.uri }
    private var shortCodeText: String { "FLX-\(viewModel.pairSession.shortCode)" }

    public var body: some View {
        VStack(spacing: 0) {
            headerBar
            if !hasSubView {
                HStack(spacing: 3) {
                    segTabButton("添加设备", active: selectedTab == 0) { selectedTab = 0 }
                    segTabButton("分享链接", active: selectedTab == 1) { selectedTab = 1 }
                }
                .padding(3)
                .background(palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 8))
                .padding(.horizontal, 16)
                .padding(.bottom, 10)
            }
            Divider().background(palette.borderHairline.color)

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let name = sasDeviceName {
                        FlxIosPairSubViews.sasBody(name: name, sasCode: sasCode, sasTrusted: sasTrusted, palette: palette)
                    } else if isScanningQr {
                        FlxIosPairSubViews.qrScanBody(scannedCode: scannedCode, torchOn: $torchOn, palette: palette)
                    } else if let guide = activeGuide {
                        FlxIosPairSubViews.guideDetailBody(guide: guide, serverGuideMode: $serverGuideMode, pairLinkFull: pairLinkFull, palette: palette) {
                            dismiss()
                            onOpenSelfSubnetEdit?()
                        }
                    } else if helpOpen {
                        FlxIosPairSubViews.helpDirectoryBody(palette: palette) { cat in activeGuide = cat; helpOpen = false }
                    } else {
                        if selectedTab == 0 { connectBody } else { shareBody }
                        nearbySection
                    }
                }
                .padding(16)
            }
            .overlay {
                if lanMenuOpen {
                    FlxIosDropdownOverlay(palette: palette, onDismiss: { lanMenuOpen = false }) {
                        VStack(alignment: .leading, spacing: 2) {
                            ForEach(wave3031Store.circles) { circle in
                                let selected = circle.circleId == wave3031Store.selectedCircleId
                                Button(action: { wave3031Store.selectedCircleId = circle.circleId; lanMenuOpen = false }) {
                                    HStack {
                                        Text(circle.displayName).font(.system(size: 12, weight: selected ? .semibold : .regular))
                                        Spacer()
                                        Text(circle.subnetCidr).font(.system(size: 10.5, design: .monospaced)).foregroundColor(palette.textMuted.color)
                                    }
                                    .foregroundColor(palette.textPrimary.color)
                                    .padding(.horizontal, 10).padding(.vertical, 7)
                                    .background(selected ? palette.bgSubtle.color : Color.clear, in: RoundedRectangle(cornerRadius: FlxIosMobileUiSpec.dropdownSelectedRadiusPt))
                                }
                                .buttonStyle(FlxIosPressFeedbackStyle())
                            }
                        }
                        .frame(width: 220)
                    }
                }
            }

            Divider().background(palette.borderHairline.color)
            footerBar.padding(.horizontal, 16).padding(.vertical, 10)
        }
        .background(palette.bgCanvas.color)
        .overlay(alignment: .bottom) {
            if let msg = toastMsg { FlxIosToastView(message: msg, palette: palette).padding(.bottom, 64) }
        }
        .onAppear {
            selectedTab = initialShareTab ? 1 : 0
            triggerNearbyScan()
        }
    }

    private var headerBar: some View {
        HStack(spacing: 8) {
            if hasSubView {
                Button(action: handleBack) {
                    Image(systemName: "chevron.left")
                        .font(.system(size: 13, weight: .semibold)).foregroundColor(palette.textSecondary.color)
                        .frame(width: 28, height: 28).background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
            Text(headerTitle).font(.system(size: 15, weight: .semibold)).foregroundColor(palette.textPrimary.color).lineLimit(1)
            Spacer()
            Button(action: { dismiss() }) {
                Image(systemName: "xmark").font(.system(size: 13, weight: .medium)).foregroundColor(palette.textSecondary.color).frame(width: 28, height: 28)
            }
            .buttonStyle(FlxIosPressFeedbackStyle())
        }
        .padding(.horizontal, 16).padding(.vertical, 12)
    }

    private var headerTitle: String {
        if sasDeviceName != nil { return "配对设备" }
        if isScanningQr { return "扫描二维码" }
        if let g = activeGuide { return g.titleZh }
        if helpOpen { return "连接帮助" }
        return "添加设备"
    }

    private var connectBody: some View {
        let match = FlxIosPairInputClassifier.detect(inputText)
        return VStack(alignment: .leading, spacing: 8) {
            ZStack(alignment: .topTrailing) {
                TextField("输入配对链接、配对短码，或局域网 IP…", text: $inputText, axis: .vertical)
                    .font(.system(size: 13, design: .monospaced))
                    .lineLimit(2...5).padding(10).padding(.trailing, 24)
                    .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                if !inputText.isEmpty {
                    Button(action: { inputText = "" }) {
                        Image(systemName: "xmark.circle.fill").font(.system(size: 14)).foregroundColor(palette.textMuted.color).padding(8)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }
            }
            HStack(spacing: 8) {
                pillActionBtn("粘贴", systemIcon: "doc.on.clipboard") { inputText = shortCodeText }
                pillActionBtn("图片", systemIcon: "photo") { inputText = pairLinkFull }
                pillActionBtn("扫码", systemIcon: "qrcode.viewfinder") { isScanningQr = true; scannedCode = nil }
                Spacer()
                if let m = match {
                    HStack(spacing: 4) {
                        Circle().fill(palette.statusSuccess.color).frame(width: 5.5, height: 5.5)
                        Text(m.labelZh).font(.system(size: 11.5, weight: .medium)).foregroundColor(palette.statusSuccess.color)
                    }
                }
            }
        }
    }

    private var shareBody: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("目标局域网").font(.system(size: 11.5)).foregroundColor(palette.textSecondary.color)
                    Text(wave3031Store.selectedCircle.subnetCidr).font(.system(size: 10.5, design: .monospaced)).foregroundColor(palette.textMuted.color)
                }
                Spacer()
                Button(action: { lanMenuOpen.toggle() }) {
                    HStack(spacing: 4) {
                        Text(wave3031Store.selectedCircle.displayName).font(.system(size: 12, weight: .medium)).foregroundColor(palette.textPrimary.color)
                        Image(systemName: FlxIosMobileUiSpec.chevronSymbol(isExpanded: lanMenuOpen))
                            .font(.system(size: 10, weight: .semibold)).foregroundColor(palette.textSecondary.color)
                    }
                    .padding(.horizontal, 9).frame(height: 28)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
            .padding(10).background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))

            embeddedCopyRow(title: "配对链接", value: "flx://pair?lan=\(wave3031Store.selectedCircleId)&token=••••••") { showToast("已复制配对链接") }
            embeddedCopyRow(title: "配对短码", value: shortCodeText, bold: true) { showToast("已复制配对短码") }
            Text("另一台设备扫码或粘贴后，在本机确认即可加入").font(.system(size: 11)).foregroundColor(palette.textMuted.color)

            Button(action: { showRelay.toggle() }) {
                HStack(spacing: 4) {
                    Image(systemName: FlxIosMobileUiSpec.chevronSymbol(isExpanded: showRelay)).font(.system(size: 10.5, weight: .semibold))
                    Text("高级：自定义中继").font(.system(size: 12))
                }
                .foregroundColor(palette.textSecondary.color)
            }
            .buttonStyle(FlxIosPressFeedbackStyle())
            if showRelay {
                TextField("自定义中继服务器（默认零 VPS 自动中继，无需填写）", text: $relayUrl)
                    .font(.system(size: 12, design: .monospaced)).padding(10)
                    .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var nearbySection: some View {
        VStack(alignment: .leading, spacing: 6) {
            Divider().background(palette.borderHairline.color)
            HStack {
                Text(scanningNearby ? "正在扫描附近的设备…" : "附近的设备").font(.system(size: 11.5, weight: .medium)).foregroundColor(palette.textSecondary.color)
                Spacer()
                Button("连接帮助") { helpOpen = true }.font(.system(size: 11)).foregroundColor(palette.textSecondary.color).buttonStyle(FlxIosPressFeedbackStyle())
                Button("刷新") { triggerNearbyScan() }.font(.system(size: 11)).foregroundColor(palette.textPrimary.color).buttonStyle(FlxIosPressFeedbackStyle())
            }
            ScrollView {
                VStack(spacing: 0) {
                    if nearbyDevices.isEmpty {
                        Text(scanningNearby ? "正在扫描附近的设备…" : "暂未发现同局域网设备")
                            .font(.system(size: 12)).foregroundColor(palette.textMuted.color)
                            .frame(maxWidth: .infinity, alignment: .leading).padding(11)
                    } else {
                        ForEach(nearbyDevices) { dev in
                            HStack(spacing: 8) {
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(dev.deviceName).font(.system(size: 12, weight: .medium)).foregroundColor(palette.textPrimary.color)
                                    Text(dev.trusted ? "\(dev.osType) · 已信任免确认" : "\(dev.osType) · 同局域网 flx").font(.system(size: 10.5)).foregroundColor(palette.textMuted.color)
                                }
                                Spacer()
                                Button(dev.trusted ? "直连" : "连接") {
                                    sasDeviceName = dev.deviceName; sasCode = dev.sasCode; sasTrusted = dev.trusted
                                }
                                .font(.system(size: 11.5, weight: .medium)).padding(.horizontal, 10).frame(height: 26)
                                .background(palette.bgRaised.color, in: RoundedRectangle(cornerRadius: 6)).foregroundColor(palette.textPrimary.color)
                                .buttonStyle(FlxIosPressFeedbackStyle())
                            }
                            .padding(.horizontal, 11).padding(.vertical, 8)
                        }
                    }
                }
            }
            .frame(maxHeight: FlxIosMobileUiSpec.nearbyListMaxHeightPt)
            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 9))
            Text("同一 Wi-Fi 或局域网中的 flx 设备会自动显示在此").font(.system(size: 11)).foregroundColor(palette.textMuted.color)
        }
    }

    private var footerBar: some View {
        HStack {
            if hasSubView {
                if isScanningQr && scannedCode == nil {
                    pillActionBtn("从相册选图", systemIcon: "photo") { scannedCode = shortCodeText }
                }
                Spacer()
                Button("返回") { handleBack() }.buttonStyle(FlxIosPressFeedbackStyle())
                if isScanningQr && scannedCode != nil {
                    primaryFooterBtn("立即连接") { inputText = scannedCode ?? ""; isScanningQr = false; scannedCode = nil; sasDeviceName = "配对设备" }
                }
            } else if selectedTab == 1 {
                Button("重新生成") { viewModel.regeneratePermanentPairCode(); showToast("已重新生成配对凭证") }.buttonStyle(FlxIosPressFeedbackStyle())
                Spacer()
                primaryFooterBtn("复制链接") { showToast("已复制配对链接") }
            } else {
                Spacer()
                Button("取消") { dismiss() }.buttonStyle(FlxIosPressFeedbackStyle())
                let match = FlxIosPairInputClassifier.detect(inputText)
                primaryFooterBtn(match?.actionButtonZh ?? "连接") {
                    if match == .subnetCidr { activeGuide = .subnet } else { sasDeviceName = "配对设备"; sasTrusted = false }
                }
                .disabled(inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
    }

    private func segTabButton(_ title: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 12.5, weight: active ? .semibold : .regular))
            .foregroundColor(active ? palette.textPrimary.color : palette.textSecondary.color)
            .frame(maxWidth: .infinity, minHeight: 30)
            .background(active ? palette.bgSegActive.color : Color.clear, in: RoundedRectangle(cornerRadius: 6))
            .buttonStyle(FlxIosPressFeedbackStyle())
    }

    private func embeddedCopyRow(title: String, value: String, bold: Bool = false, onCopy: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.system(size: 11.5)).foregroundColor(palette.textSecondary.color)
            HStack(spacing: 6) {
                Text(value).font(.system(size: bold ? 12.5 : 11.5, weight: bold ? .medium : .regular, design: .monospaced))
                    .foregroundColor(palette.textPrimary.color).lineLimit(1)
                Spacer()
                Button(action: onCopy) {
                    Image(systemName: "doc.on.doc").font(.system(size: 12)).foregroundColor(palette.textSecondary.color).frame(width: 26, height: 26)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
            .padding(.horizontal, 10).frame(height: 32).background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 7))
        }
    }

    private func pillActionBtn(_ title: String, systemIcon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 4) { Image(systemName: systemIcon).font(.system(size: 11.5)); Text(title).font(.system(size: 12)) }
                .padding(.horizontal, 9).frame(height: 28)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 7)).foregroundColor(palette.textPrimary.color)
        }
        .buttonStyle(FlxIosPressFeedbackStyle())
    }

    private func primaryFooterBtn(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 12.5, weight: .semibold)).padding(.horizontal, 14).frame(height: 32)
            .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8)).foregroundColor(palette.accentContrast.color)
            .buttonStyle(FlxIosPressFeedbackStyle())
    }

    private func triggerNearbyScan() {
        scanningNearby = true
        _ = FlxIosRpcBuilder.meshNearbyDiscover()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { scanningNearby = false }
    }

    private func handleBack() {
        if sasDeviceName != nil { sasDeviceName = nil; return }
        if isScanningQr { isScanningQr = false; scannedCode = nil; return }
        if activeGuide != nil { activeGuide = nil; helpOpen = true; return }
        helpOpen = false
    }

    private func showToast(_ text: String) {
        toastMsg = text
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.8) { if toastMsg == text { toastMsg = nil } }
    }
}
#endif
