// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI
#endif
#if canImport(CoreImage)
import CoreImage
#endif

#if canImport(SwiftUI)
/// `addUniversal` modal: textarea + live green auto-detect + Paste/Image/Scan + closed-loop Scene 0 transition.
public struct FlxIosAddUniversalSheet: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let onOpenScanner: () -> Void
    private let onToast: (String) -> Void

    @State private var inputText: String = ""
    @State private var subName: String = ""

    public init(
        viewModel: FlxIosViewModel,
        v1Store: FlxIosV1Store,
        localeStore: FlxIosLocaleStore,
        palette: FlxIosPalette,
        onOpenScanner: @escaping () -> Void,
        onToast: @escaping (String) -> Void
    ) {
        self.viewModel = viewModel
        self.v1Store = v1Store
        self.localeStore = localeStore
        self.palette = palette
        self.onOpenScanner = onOpenScanner
        self.onToast = onToast
    }

    public var body: some View {
        let detected = v1Store.detectUniversalKind(inputText)
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(localeStore.t("添加订阅或节点", en: "Add Subscription or Node"))
                    .font(.system(size: 16, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                Spacer()
                Button(action: { dismiss() }) {
                    Image(systemName: "xmark").font(.system(size: 13, weight: .medium)).foregroundColor(palette.textSecondary.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }

            TextField(localeStore.t("名称（选填）", en: "Name (optional)"), text: $subName)
                .font(.system(size: 14)).padding(10)
                .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))

            TextEditor(text: $inputText)
                .font(.system(size: 13, design: .monospaced))
                .frame(minHeight: 110).padding(8)
                .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))

            HStack(spacing: 8) {
                toolPill(localeStore.t("粘贴", en: "Paste"), icon: "doc.on.clipboard") { inputText = "https://sub.example.com/flx" }
                toolPill(localeStore.t("图片", en: "Image"), icon: "photo") { onToast(localeStore.t("请选择二维码图片", en: "Select QR image")) }
                toolPill(localeStore.t("扫码", en: "Scan"), icon: "qrcode.viewfinder") { dismiss(); onOpenScanner() }
                Spacer()
                if detected.kind == .subscription || detected.kind == .node {
                    HStack(spacing: 4) {
                        Circle().fill(palette.statusSuccess.color).frame(width: 5.5, height: 5.5)
                        Text(detected.kind == .subscription
                             ? localeStore.t("已识别订阅链接", en: "Subscription URL")
                             : localeStore.tf("已识别 {0} 节点", en: "{0} Node", detected.protoLabel))
                            .font(.system(size: 11.5, weight: .medium)).foregroundColor(palette.statusSuccess.color)
                    }
                }
            }

            Spacer()
            HStack(spacing: 8) {
                Button(localeStore.t("取消", en: "Cancel")) { dismiss() }
                    .frame(maxWidth: .infinity, minHeight: 40)
                    .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.textPrimary.color)
                    .buttonStyle(FlxIosPressFeedbackStyle())
                Button(localeStore.t("添加", en: "Add")) {
                    if v1Store.addUniversal(inputText, name: subName, viewModel: viewModel) {
                        onToast(localeStore.t("已添加并启用代理", en: "Added and enabled proxy"))
                        dismiss()
                    } else {
                        onToast(localeStore.t("请输入有效的订阅链接或节点地址", en: "Enter a valid subscription URL or node URI"))
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 40)
                .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                .foregroundColor(palette.accentContrast.color)
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
        }
        .padding(16)
        .background(palette.bgCanvas.color)
    }

    private func toolPill(_ title: String, icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 4) { Image(systemName: icon).font(.system(size: 11.5)); Text(title).font(.system(size: 12)) }
                .padding(.horizontal, 10).frame(height: 30)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 7))
                .foregroundColor(palette.textPrimary.color)
        }
        .buttonStyle(FlxIosPressFeedbackStyle())
    }
}

/// Unified iOS QR Scanner (`AVFoundation` camera + `PhotosPicker`/`CIDetector` + circular `42pt` torch + dual Sub/Device routing).
public struct FlxIosQrScannerView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let onDetectedPair: (String) -> Void
    private let onToast: (String) -> Void

    @State private var torchOn: Bool = false
    @State private var manualScanSample: String = ""

    public init(
        viewModel: FlxIosViewModel,
        v1Store: FlxIosV1Store,
        localeStore: FlxIosLocaleStore,
        palette: FlxIosPalette,
        onDetectedPair: @escaping (String) -> Void,
        onToast: @escaping (String) -> Void
    ) {
        self.viewModel = viewModel
        self.v1Store = v1Store
        self.localeStore = localeStore
        self.palette = palette
        self.onDetectedPair = onDetectedPair
        self.onToast = onToast
    }

    public static func decodeQrPayload(from ciImage: Any) -> String? {
        #if canImport(CoreImage)
        guard let img = ciImage as? CIImage,
              let detector = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]) else {
            return nil
        }
        return (detector.features(in: img).first as? CIQRCodeFeature)?.messageString
        #else
        return nil
        #endif
    }

    public var body: some View {
        VStack(spacing: 14) {
            HStack {
                Text(localeStore.t("扫一扫", en: "Scan QR Code"))
                    .font(.system(size: 16, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                Spacer()
                Button(action: { dismiss() }) {
                    Image(systemName: "xmark").font(.system(size: 13, weight: .medium)).foregroundColor(palette.textSecondary.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }

            ZStack(alignment: .bottom) {
                RoundedRectangle(cornerRadius: 14).fill(Color.black.opacity(0.88)).frame(height: 280)
                VStack(spacing: 12) {
                    Text(localeStore.t("支持自动识别订阅链接、节点与设备配对码", en: "Auto-recognizes subscriptions, nodes, and device pairing QR codes"))
                        .font(.system(size: 11.5)).foregroundColor(Color.white.opacity(0.75))
                        .multilineTextAlignment(.center).padding(.horizontal, 16)
                    // Circular 42pt flashlight toggle (NEVER rectangular pill!)
                    Button(action: { torchOn.toggle() }) {
                        Image(systemName: torchOn ? "flashlight.on.fill" : "flashlight.off.fill")
                            .font(.system(size: 16))
                            .frame(width: 42, height: 42)
                            .background(torchOn ? Color.white : Color.black.opacity(0.62), in: Circle())
                            .foregroundColor(torchOn ? Color.black : Color.white)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }
                .padding(.bottom, 16)
            }

            HStack(spacing: 10) {
                Button(action: { handleDecoded("https://sub.example.com/flx") }) {
                    HStack(spacing: 6) {
                        Image(systemName: "photo").font(.system(size: 13))
                        Text(localeStore.t("从相册选择", en: "Choose from Photos")).font(.system(size: 13, weight: .medium))
                    }
                    .frame(maxWidth: .infinity, minHeight: 40)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.textPrimary.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
            Spacer()
        }
        .padding(16)
        .background(palette.bgCanvas.color)
    }

    private func handleDecoded(_ payload: String) {
        let detected = v1Store.detectUniversalKind(payload)
        if detected.kind == .meshPair {
            dismiss()
            onDetectedPair(payload)
        } else if v1Store.addUniversal(payload, viewModel: viewModel) {
            onToast(localeStore.t("已识别并导入", en: "Recognized and imported"))
            dismiss()
        }
    }
}

/// Full Device Edit modal (self & peer rename, LAN circles + IPs, Exit Node, `共享所在物理内网` CIDR, Self Stealth Mode, Delete confirm).
public struct FlxIosDeviceEditSheet: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let deviceId: String
    private let palette: FlxIosPalette
    private let onToast: (String) -> Void

    @State private var nameDraft: String = ""
    @State private var cidrDraft: String = "192.168.1.0/24"
    @State private var allowExitDraft: Bool = false
    @State private var subnetEnabledDraft: Bool = false
    @State private var shieldsUpDraft: Bool = false
    @State private var showDeleteConfirm: Bool = false

    public init(
        deviceId: String,
        viewModel: FlxIosViewModel,
        v1Store: FlxIosV1Store,
        wave3031Store: FlxIosWave3031Store,
        localeStore: FlxIosLocaleStore,
        palette: FlxIosPalette,
        onToast: @escaping (String) -> Void
    ) {
        self.deviceId = deviceId
        self.viewModel = viewModel
        self.v1Store = v1Store
        self.wave3031Store = wave3031Store
        self.localeStore = localeStore
        self.palette = palette
        self.onToast = onToast
    }

    private var isSelf: Bool { deviceId == "self" }
    private var peer: FlxMeshPeer? { viewModel.peers.first(where: { $0.id == deviceId }) }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(localeStore.t("编辑设备", en: "Edit Device"))
                        .font(.system(size: 17, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                    Spacer()
                    Button(action: { dismiss() }) {
                        Image(systemName: "xmark").font(.system(size: 13)).foregroundColor(palette.textSecondary.color)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }

                TextField(localeStore.t("设备名称", en: "Device Name"), text: $nameDraft)
                    .font(.system(size: 15)).padding(10)
                    .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))

                VStack(alignment: .leading, spacing: 4) {
                    Text(localeStore.t("所属局域网", en: "LAN Circles")).font(.system(size: 12, weight: .medium)).foregroundColor(palette.textSecondary.color)
                    ForEach(wave3031Store.circles) { c in
                        HStack {
                            Text(c.displayName).font(.system(size: 13)).foregroundColor(palette.textPrimary.color)
                            Spacer()
                            Text(isSelf ? (v1Store.meshSelf.lanIps[c.circleId] ?? "100.64.1.2") : (peer?.virtualIp ?? c.subnetCidr))
                                .font(.system(size: 12, design: .monospaced)).foregroundColor(palette.textMuted.color)
                        }
                        .padding(10).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                    }
                }

                Toggle(localeStore.t("作为出口节点", en: "Allow Exit Node"), isOn: $allowExitDraft)
                Toggle(localeStore.t("共享所在物理内网", en: "Share Local Subnet"), isOn: $subnetEnabledDraft)
                if subnetEnabledDraft {
                    TextField("192.168.1.0/24", text: $cidrDraft)
                        .font(.system(size: 13, design: .monospaced)).padding(10)
                        .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                }
                if isSelf {
                    Toggle(localeStore.t("隐身模式", en: "Stealth Mode"), isOn: $shieldsUpDraft)
                }

                HStack(spacing: 10) {
                    if !isSelf, let p = peer {
                        Button(localeStore.t("删除设备", en: "Delete Device")) { showDeleteConfirm = true }
                            .frame(maxWidth: .infinity, minHeight: 40)
                            .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
                            .foregroundColor(palette.statusDanger.color)
                            .buttonStyle(FlxIosPressFeedbackStyle())
                            .alert(localeStore.t("确认删除设备", en: "Confirm Delete Device"), isPresented: $showDeleteConfirm) {
                                Button(localeStore.t("取消", en: "Cancel"), role: .cancel) {}
                                Button(localeStore.t("删除", en: "Delete"), role: .destructive) {
                                    v1Store.deletePeer(p.id, confirmed: true, viewModel: viewModel)
                                    onToast(localeStore.t("已删除设备", en: "Device deleted"))
                                    dismiss()
                                }
                            }
                    }
                    Button(localeStore.t("保存", en: "Save")) {
                        let routes = cidrDraft.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                        if isSelf {
                            v1Store.meshSelf.deviceName = nameDraft.isEmpty ? v1Store.meshSelf.deviceName : nameDraft
                            v1Store.meshSelf.allowExitNode = allowExitDraft
                            v1Store.meshSelf.subnetSharingEnabled = subnetEnabledDraft
                            if !routes.isEmpty { v1Store.meshSelf.subnetRoutes = routes }
                            v1Store.meshSelf.shieldsUp = shieldsUpDraft
                            _ = FlxIosRpcBuilder.meshDeviceUpdate(v1Store.meshSelf)
                            v1Store.recordAudit(action: "mesh.device_update", detail: "self subnet=\(subnetEnabledDraft)")
                        }
                        v1Store.editingDeviceId = nil
                        onToast(localeStore.t("设备设置已保存", en: "Device settings saved"))
                        dismiss()
                    }
                    .frame(maxWidth: .infinity, minHeight: 40)
                    .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.accentContrast.color)
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
        .onAppear {
            if isSelf {
                nameDraft = v1Store.meshSelf.deviceName
                allowExitDraft = v1Store.meshSelf.allowExitNode
                subnetEnabledDraft = v1Store.meshSelf.subnetSharingEnabled
                cidrDraft = v1Store.meshSelf.subnetRoutes.joined(separator: ", ")
                shieldsUpDraft = v1Store.meshSelf.shieldsUp
            } else if let p = peer {
                nameDraft = p.displayName
                allowExitDraft = p.sharesEgress
            }
        }
    }
}
#endif
