// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Fixed 2-line Mobile Proxy Hero card (0pt height delta between ON & OFF) with localized copy & mode-tinted toggle.
public struct FlxIosMobileProxyHeroCard: View {
    @ObservedObject private var localeStore: FlxIosLocaleStore
    @Binding private var connected: Bool
    private let routingMode: FlxRoutingMode
    private let downText: String
    private let upText: String
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat

    @MainActor public init(
        connected: Binding<Bool>,
        routingMode: FlxRoutingMode = .rule,
        downText: String = "1.2 MB/s",
        upText: String = "0.3 MB/s",
        palette: FlxIosPalette,
        hairlinePx: CGFloat,
        localeStore: FlxIosLocaleStore? = nil
    ) {
        self._connected = connected
        self.routingMode = routingMode
        self.downText = downText
        self.upText = upText
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.localeStore = localeStore ?? FlxIosLocaleStore()
    }

    private var toggleTint: Color {
        switch routingMode {
        case .rule: return palette.statusSuccess.color
        case .global: return palette.statusAmber.color
        case .direct: return palette.textSecondary.color
        }
    }

    public var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(connected ? localeStore.t("代理已开启", en: "Proxy Enabled") : localeStore.t("代理已关闭", en: "Proxy Off"))
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                    .lineLimit(1)
                Text(connected
                     ? "↓ \(downText) · ↑ \(upText)"
                     : localeStore.t("当前不经过 flx 代理，全部流量直接连接", en: "Direct connection without flx proxy"))
                    .font(.system(size: 11, design: connected ? .monospaced : .default))
                    .foregroundColor(palette.textSecondary.color)
                    .lineLimit(1)
            }
            .frame(minHeight: 36, alignment: .leading)
            Spacer()
            Toggle("", isOn: $connected)
                .labelsHidden()
                .tint(toggleTint)
        }
        .padding(14)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }
}

/// Scene 0 vertically centered 2-card welcome with bottom caption (zero scroll & zero FAB collision on iPhone).
public struct FlxIosSceneZeroView: View {
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let isIpadRegular: Bool
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat
    private let onAddProxy: () -> Void
    private let onOpenPair: (_ shareTab: Bool) -> Void

    @MainActor public init(
        isIpadRegular: Bool,
        palette: FlxIosPalette,
        hairlinePx: CGFloat,
        localeStore: FlxIosLocaleStore? = nil,
        onAddProxy: @escaping () -> Void,
        onOpenPair: @escaping (_ shareTab: Bool) -> Void
    ) {
        self.isIpadRegular = isIpadRegular
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.onAddProxy = onAddProxy
        self.onOpenPair = onOpenPair
    }

    public var body: some View {
        VStack(spacing: 14) {
            Spacer(minLength: 8)
            FlxIosBrandMark(size: 38, isDark: palette.isDark)
            VStack(spacing: 4) {
                Text(localeStore.t("开始使用 flx", en: "Get started with flx"))
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                Text(localeStore.t("导入订阅开启加密代理，或将你的所有设备连成专属私密网络", en: "Import a subscription for encrypted proxy or connect your devices into a private mesh"))
                    .font(.system(size: 12))
                    .foregroundColor(palette.textSecondary.color)
                    .multilineTextAlignment(.center)
            }
            if isIpadRegular {
                HStack(alignment: .top, spacing: 12) {
                    FlxIosProxyEmptyCard(palette: palette, hairlinePx: hairlinePx, localeStore: localeStore, onAddProxy: onAddProxy)
                    FlxIosMeshEmptyCard(palette: palette, hairlinePx: hairlinePx, localeStore: localeStore, onOpenPair: onOpenPair)
                }
            } else {
                VStack(spacing: 12) {
                    FlxIosProxyEmptyCard(palette: palette, hairlinePx: hairlinePx, localeStore: localeStore, onAddProxy: onAddProxy)
                    FlxIosMeshEmptyCard(palette: palette, hairlinePx: hairlinePx, localeStore: localeStore, onOpenPair: onOpenPair)
                }
            }
            Text(localeStore.t("完成任意一项配置后，首页将自动切换为实时网络总览", en: "Once configured, Home automatically switches to live network overview"))
                .font(.system(size: 11.5))
                .foregroundColor(palette.textMuted.color)
                .multilineTextAlignment(.center)
                .padding(.top, 2)
            Spacer(minLength: 48)
        }
        .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
        .frame(maxWidth: isIpadRegular ? 680 : .infinity, maxHeight: .infinity)
        .frame(maxWidth: .infinity)
    }
}

public struct FlxIosProxyEmptyCard: View {
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat
    private let onAddProxy: () -> Void

    @MainActor public init(palette: FlxIosPalette, hairlinePx: CGFloat, localeStore: FlxIosLocaleStore? = nil, onAddProxy: @escaping () -> Void) {
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.onAddProxy = onAddProxy
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.t("代理上网", en: "Proxy Internet"))
                .font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            Text(localeStore.t("导入订阅链接或单个节点，按规则加密访问互联网", en: "Import a subscription or node for encrypted rule-based browsing"))
                .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
            Button(action: onAddProxy) {
                HStack(spacing: 4) {
                    Image(systemName: "plus").font(.system(size: 12, weight: .semibold))
                    Text(localeStore.t("添加订阅或节点", en: "Add Subscription or Node")).font(.system(size: 12.5, weight: .semibold))
                }
                .padding(.horizontal, 12).frame(minHeight: 34)
                .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                .foregroundColor(palette.accentContrast.color)
            }
            .buttonStyle(FlxIosPressFeedbackStyle())
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(14)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }
}

public struct FlxIosMeshEmptyCard: View {
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat
    private let onOpenPair: (_ shareTab: Bool) -> Void

    @MainActor public init(palette: FlxIosPalette, hairlinePx: CGFloat, localeStore: FlxIosLocaleStore? = nil, onOpenPair: @escaping (_ shareTab: Bool) -> Void) {
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.onOpenPair = onOpenPair
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.t("连接你的所有设备", en: "Connect all your devices"))
                .font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            Text(localeStore.t("将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连", en: "Connect computers, phones, and servers into a private direct network"))
                .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
            HStack(spacing: 8) {
                Button(action: { onOpenPair(false) }) {
                    HStack(spacing: 4) {
                        Image(systemName: "plus").font(.system(size: 12, weight: .semibold))
                        Text(localeStore.t("添加设备", en: "Add Device")).font(.system(size: 12.5, weight: .semibold))
                    }
                    .padding(.horizontal, 12).frame(minHeight: 34)
                    .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.accentContrast.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
                Button(action: { onOpenPair(true) }) {
                    HStack(spacing: 4) {
                        Image(systemName: "square.and.arrow.up").font(.system(size: 12, weight: .medium))
                        Text(localeStore.t("分享链接", en: "Share Link")).font(.system(size: 12.5, weight: .medium))
                    }
                    .padding(.horizontal, 12).frame(minHeight: 34)
                    .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.textPrimary.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(14)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }
}

/// Interactive iPadOS / Desktop Home Topology Canvas (`本机 -> flx -> 出口节点`).
public struct FlxIosTopologyCard: View {
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let selfIp: String
    private let modeLabel: String
    private let exitLabel: String
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat

    @MainActor public init(
        selfIp: String,
        modeLabel: String,
        exitLabel: String,
        palette: FlxIosPalette,
        hairlinePx: CGFloat,
        localeStore: FlxIosLocaleStore? = nil
    ) {
        self.selfIp = selfIp
        self.modeLabel = modeLabel
        self.exitLabel = exitLabel
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.localeStore = localeStore ?? FlxIosLocaleStore()
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(localeStore.t("实时网络拓扑", en: "Live Network Topology")).font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            HStack(spacing: 8) {
                topoBox(title: localeStore.t("本机", en: "This Device"), sub: selfIp)
                Text("→").foregroundColor(palette.textMuted.color)
                topoBox(title: "flx", sub: modeLabel)
                Text("→").foregroundColor(palette.textMuted.color)
                topoBox(title: localeStore.t("当前出口", en: "Exit"), sub: exitLabel)
            }
        }
        .padding(16).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }

    private func topoBox(title: String, sub: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.system(size: 12, weight: .semibold)).foregroundColor(palette.textPrimary.color).lineLimit(1)
            Text(sub).font(.system(size: 10.5, design: .monospaced)).foregroundColor(palette.textMuted.color).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(10)
        .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
    }
}
#endif
