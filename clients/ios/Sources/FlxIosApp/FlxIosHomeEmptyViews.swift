// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Scene 0 / Scene 1 / Scene 2 empty-state cards & fixed 2-line Mobile Proxy Hero card for `FlxIosHomeView`.
public struct FlxIosMobileProxyHeroCard: View {
    @Binding private var connected: Bool
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat

    public init(connected: Binding<Bool>, palette: FlxIosPalette, hairlinePx: CGFloat) {
        self._connected = connected
        self.palette = palette
        self.hairlinePx = hairlinePx
    }

    public var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 3) {
                Text(connected ? "代理已开启" : "代理已关闭")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                Text(FlxIosMobileUiSpec.proxySecondLine(connected: connected, downText: "1.2 MB/s", upText: "0.3 MB/s"))
                    .font(.system(size: 11, design: connected ? .monospaced : .default))
                    .foregroundColor(palette.textSecondary.color)
                    .lineLimit(1)
            }
            Spacer()
            Toggle("", isOn: $connected).labelsHidden()
        }
        .padding(14)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }
}

public struct FlxIosSceneZeroView: View {
    private let isIpadRegular: Bool
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat
    private let onAddProxy: () -> Void
    private let onOpenPair: (_ shareTab: Bool) -> Void

    public init(
        isIpadRegular: Bool,
        palette: FlxIosPalette,
        hairlinePx: CGFloat,
        onAddProxy: @escaping () -> Void,
        onOpenPair: @escaping (_ shareTab: Bool) -> Void
    ) {
        self.isIpadRegular = isIpadRegular
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.onAddProxy = onAddProxy
        self.onOpenPair = onOpenPair
    }

    public var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(spacing: 14) {
                    FlxIosBrandMark(size: 38, isDark: palette.isDark)
                    VStack(spacing: 4) {
                        Text("开始使用 flx")
                            .font(.system(size: 18, weight: .semibold))
                            .foregroundColor(palette.textPrimary.color)
                        Text("导入订阅开启加密代理，或将你的所有设备连成专属私密网络")
                            .font(.system(size: 12))
                            .foregroundColor(palette.textSecondary.color)
                            .multilineTextAlignment(.center)
                    }
                    if isIpadRegular {
                        HStack(alignment: .top, spacing: 12) {
                            FlxIosProxyEmptyCard(palette: palette, hairlinePx: hairlinePx, onAddProxy: onAddProxy)
                            FlxIosMeshEmptyCard(palette: palette, hairlinePx: hairlinePx, onOpenPair: onOpenPair)
                        }
                    } else {
                        VStack(spacing: 12) {
                            FlxIosProxyEmptyCard(palette: palette, hairlinePx: hairlinePx, onAddProxy: onAddProxy)
                            FlxIosMeshEmptyCard(palette: palette, hairlinePx: hairlinePx, onOpenPair: onOpenPair)
                        }
                    }
                }
                .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
                .padding(.vertical, 16)
                .frame(maxWidth: isIpadRegular ? 680 : .infinity, minHeight: max(0, geo.size.height))
                .frame(maxWidth: .infinity)
            }
        }
    }
}

public struct FlxIosProxyEmptyCard: View {
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat
    private let onAddProxy: () -> Void

    public init(palette: FlxIosPalette, hairlinePx: CGFloat, onAddProxy: @escaping () -> Void) {
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.onAddProxy = onAddProxy
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("代理上网").font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            Text("导入订阅链接或单个节点，按规则加密访问互联网")
                .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
            Button("+ 添加订阅或节点", action: onAddProxy)
                .font(.system(size: 12.5, weight: .semibold))
                .padding(.horizontal, 12).frame(minHeight: 34)
                .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                .foregroundColor(palette.accentContrast.color)
                .buttonStyle(FlxIosPressFeedbackStyle())
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(14)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: hairlinePx))
    }
}

public struct FlxIosMeshEmptyCard: View {
    private let palette: FlxIosPalette
    private let hairlinePx: CGFloat
    private let onOpenPair: (_ shareTab: Bool) -> Void

    public init(palette: FlxIosPalette, hairlinePx: CGFloat, onOpenPair: @escaping (_ shareTab: Bool) -> Void) {
        self.palette = palette
        self.hairlinePx = hairlinePx
        self.onOpenPair = onOpenPair
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("连接你的所有设备").font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            Text("将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连")
                .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
            HStack(spacing: 8) {
                Button(action: { onOpenPair(false) }) {
                    HStack(spacing: 4) {
                        Image(systemName: "plus").font(.system(size: 12, weight: .semibold))
                        Text("添加设备").font(.system(size: 12.5, weight: .semibold))
                    }
                    .padding(.horizontal, 12).frame(minHeight: 34)
                    .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.accentContrast.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
                Button(action: { onOpenPair(true) }) {
                    HStack(spacing: 4) {
                        Image(systemName: "square.and.arrow.up").font(.system(size: 12, weight: .medium))
                        Text("分享链接").font(.system(size: 12.5, weight: .medium))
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
#endif
