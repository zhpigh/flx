// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Single-column V1 Mesh view (`[ + ]` + `[Scan | More]`, unified `[All Devices ▾ | Search... | All ▾]` bar,
/// LAN circle header, 2-line 32x32 icon-tile self + peer rows with copy IP and `⋯` -> Device Edit modal).
public struct FlxIosMeshView: View {
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let onOpenPair: (_ shareTab: Bool) -> Void
    private let onOpenScanner: () -> Void
    private let onEditDevice: (_ deviceId: String) -> Void
    private let onToast: (String) -> Void

    @State private var searchQuery: String = ""
    @State private var statusFilter: String = "all"

    @MainActor public init(
        viewModel: FlxIosViewModel,
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store(),
        v1Store: FlxIosV1Store = FlxIosV1Store(),
        localeStore: FlxIosLocaleStore? = nil,
        palette: FlxIosPalette,
        onOpenPair: @escaping (_ shareTab: Bool) -> Void = { _ in },
        onOpenScanner: @escaping () -> Void = {},
        onEditDevice: @escaping (_ deviceId: String) -> Void = { _ in },
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.palette = palette
        self.onOpenPair = onOpenPair
        self.onOpenScanner = onOpenScanner
        self.onEditDevice = onEditDevice
        self.onToast = onToast
    }

    public var body: some View {
        let lan = wave3031Store.selectedCircle
        let filteredPeers = viewModel.peers.filter { p in
            let okSearch = searchQuery.isEmpty || p.displayName.localizedCaseInsensitiveContains(searchQuery) || p.virtualIp.contains(searchQuery)
            let okStatus = statusFilter == "all" || (statusFilter == "online" && p.lifecycleState == .connected)
            return okSearch && okStatus
        }

        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                // Top action bar: [ + Add Device ] + [Scan | More]
                HStack(spacing: 8) {
                    Button(action: { onOpenPair(false) }) {
                        HStack(spacing: 4) {
                            Image(systemName: "plus").font(.system(size: 12, weight: .semibold))
                            Text(localeStore.t("添加设备", en: "Add Device")).font(.system(size: 12.5, weight: .semibold))
                        }
                        .padding(.horizontal, 12).frame(height: 34)
                        .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(palette.accentContrast.color)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())

                    Button(action: { onOpenPair(true) }) {
                        Text(localeStore.t("分享链接", en: "Share Link")).font(.system(size: 12.5, weight: .medium))
                            .padding(.horizontal, 10).frame(height: 34)
                            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                            .foregroundColor(palette.textPrimary.color)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())

                    Spacer()
                    Button(action: onOpenScanner) {
                        Image(systemName: "qrcode.viewfinder").font(.system(size: 14))
                            .frame(width: 34, height: 34)
                            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                            .foregroundColor(palette.textPrimary.color)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }

                // Unified search bar: [All Devices ▾ | Search... | All ▾]
                HStack(spacing: 6) {
                    Menu {
                        ForEach(wave3031Store.circles) { c in
                            Button("\(c.displayName) (\(c.subnetCidr))") { wave3031Store.selectedCircleId = c.circleId }
                        }
                    } label: {
                        HStack(spacing: 3) {
                            Text(localeStore.t("全部设备", en: "All Devices")).font(.system(size: 12, weight: .medium))
                            Image(systemName: "chevron.down").font(.system(size: 9.5))
                        }
                        .padding(.horizontal, 8).frame(height: 30)
                        .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 6))
                        .foregroundColor(palette.textPrimary.color)
                    }
                    TextField(localeStore.t("搜索设备名称或 IP...", en: "Search device name or IP..."), text: $searchQuery)
                        .font(.system(size: 13)).foregroundColor(palette.textPrimary.color)
                    Menu {
                        Button(localeStore.t("全部", en: "All")) { statusFilter = "all" }
                        Button(localeStore.t("在线", en: "Online")) { statusFilter = "online" }
                    } label: {
                        HStack(spacing: 3) {
                            Text(statusFilter == "all" ? localeStore.t("全部", en: "All") : localeStore.t("在线", en: "Online")).font(.system(size: 12))
                            Image(systemName: "chevron.down").font(.system(size: 9.5))
                        }
                        .padding(.horizontal, 8).frame(height: 30)
                        .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 6))
                        .foregroundColor(palette.textSecondary.color)
                    }
                }
                .padding(6)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))

                // LAN Circle Card
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text(lan.displayName).font(.system(size: 13.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                        Text(lan.subnetCidr).font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textMuted.color)
                        Spacer()
                    }
                    // Self Device Row (32x32 icon tile)
                    deviceRow(
                        id: "self",
                        icon: "iphone",
                        name: v1Store.meshSelf.deviceName,
                        badge: localeStore.t("本机", en: "This Device"),
                        ip: v1Store.meshSelf.lanIps[lan.circleId] ?? "100.64.1.2"
                    )
                    if filteredPeers.isEmpty {
                        Text(localeStore.t("尚未连接其他设备", en: "No other devices connected"))
                            .font(.system(size: 12)).foregroundColor(palette.textMuted.color).padding(.vertical, 6)
                    } else {
                        ForEach(filteredPeers) { peer in
                            deviceRow(
                                id: peer.id,
                                icon: "laptopcomputer",
                                name: peer.displayName,
                                badge: peer.lifecycleState == .connected ? localeStore.t("在线", en: "Online") : localeStore.t("离线", en: "Offline"),
                                ip: peer.virtualIp
                            )
                        }
                    }
                }
                .padding(12)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }

    private func deviceRow(id: String, icon: String, name: String, badge: String, ip: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .font(.system(size: 14))
                .foregroundColor(palette.textPrimary.color)
                .frame(width: 32, height: 32)
                .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(name).font(.system(size: 13.5, weight: .medium)).foregroundColor(palette.textPrimary.color)
                    Text(badge).font(.system(size: 10.5)).foregroundColor(palette.textSecondary.color)
                        .padding(.horizontal, 6).padding(.vertical, 1)
                        .background(palette.bgSubtle.color, in: Capsule())
                }
                Button(action: { onToast(localeStore.tf("已复制 IP：{0}", en: "Copied IP: {0}", ip)) }) {
                    Text(ip).font(.system(size: 11.5, design: .monospaced)).foregroundColor(palette.textMuted.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
            Spacer()
            Button(action: { onEditDevice(id) }) {
                Image(systemName: "ellipsis").font(.system(size: 13)).foregroundColor(palette.textSecondary.color).frame(width: 30, height: 30)
            }
            .buttonStyle(FlxIosPressFeedbackStyle())
        }
        .padding(.vertical, 4)
    }
}
#endif
