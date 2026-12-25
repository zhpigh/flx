// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Press-highlight feedback style for iOS buttons, tabs, and list rows.
public struct FlxIosPressFeedbackStyle: ButtonStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(configuration.isPressed ? 0.68 : 1.0)
            .scaleEffect(configuration.isPressed ? 0.985 : 1.0)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// Logo-free monochrome capsule (1-line) / rounded (multi-line) iOS toast.
public struct FlxIosToastView: View {
    public let message: String
    public let palette: FlxIosPalette

    public init(message: String, palette: FlxIosPalette) {
        self.message = message
        self.palette = palette
    }

    public var body: some View {
        let multiLine = message.contains("\n") || message.count > 26
        let radius = multiLine ? FlxIosMobileUiSpec.toastMultiLineRadiusPt : FlxIosMobileUiSpec.toastSingleLineRadiusPt
        let fill = palette.isDark ? Color(red: 0x26 / 255.0, green: 0x26 / 255.0, blue: 0x26 / 255.0)
            : Color(red: 0x1A / 255.0, green: 0x1A / 255.0, blue: 0x1A / 255.0)
        Text(message)
            .font(.system(size: 12.5, weight: .medium))
            .foregroundColor(Color(red: 0xF5 / 255.0, green: 0xF5 / 255.0, blue: 0xF5 / 255.0))
            .multilineTextAlignment(.center)
            .padding(.horizontal, 14)
            .padding(.vertical, multiLine ? 9 : 7)
            .background(fill, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(palette.isDark ? Color.white.opacity(0.16) : Color.clear, lineWidth: 0.5)
            )
    }
}

/// Mobile dropdown overlay container (`5pt` outer frame padding, `6pt` rounded selected item, caret arrow,
/// translucent backdrop strictly between status bar & nav bar).
public struct FlxIosDropdownOverlay<Content: View>: View {
    private let palette: FlxIosPalette
    private let onDismiss: () -> Void
    private let content: Content

    public init(palette: FlxIosPalette, onDismiss: @escaping () -> Void, @ViewBuilder content: () -> Content) {
        self.palette = palette
        self.onDismiss = onDismiss
        self.content = content()
    }

    public var body: some View {
        ZStack(alignment: .topTrailing) {
            Color.black.opacity(palette.isDark ? 0.36 : 0.16)
                .onTapGesture { onDismiss() }
            content
                .padding(FlxIosMobileUiSpec.dropdownFramePaddingPt)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
                .shadow(color: Color.black.opacity(palette.isDark ? 0.42 : 0.14), radius: 12, y: 4)
                .padding(8)
        }
    }
}

/// QR scan, 6-digit SAS waiting, and 5-category Connection Help subviews for `FlxIosPairSheetView`.
public struct FlxIosPairSubViews {
    public static func qrScanBody(
        scannedCode: String?,
        torchOn: Binding<Bool>,
        palette: FlxIosPalette
    ) -> some View {
        VStack(spacing: 12) {
            if let code = scannedCode {
                Text("已识别配对二维码").font(.system(size: 14.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                Text(code).font(.system(size: 12, design: .monospaced)).foregroundColor(palette.textSecondary.color)
            } else {
                ZStack(alignment: .bottom) {
                    RoundedRectangle(cornerRadius: 12).fill(Color.black.opacity(0.84)).frame(height: 220)
                    Button(action: { torchOn.wrappedValue.toggle() }) {
                        Image(systemName: torchOn.wrappedValue ? "flashlight.on.fill" : "flashlight.off.fill")
                            .font(.system(size: 16))
                            .frame(width: 42, height: 42)
                            .background(torchOn.wrappedValue ? Color.white : Color.black.opacity(0.65), in: Circle())
                            .foregroundColor(torchOn.wrappedValue ? Color.black : Color.white)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                    .padding(.bottom, 12)
                }
                Text("将另一台设备的配对二维码对准取景框")
                    .font(.system(size: 11.5)).foregroundColor(palette.textSecondary.color)
            }
        }
    }

    public static func sasBody(
        name: String,
        sasCode: String,
        sasTrusted: Bool,
        palette: FlxIosPalette
    ) -> some View {
        VStack(spacing: 12) {
            Text(sasTrusted ? "正在免确认直连「\(name)」…" : "等待「\(name)」确认…")
                .font(.system(size: 14, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            if !sasTrusted {
                VStack(spacing: 4) {
                    Text("6 位安全核对码").font(.system(size: 11)).foregroundColor(palette.textMuted.color)
                    Text(sasCode).font(.system(size: 24, weight: .semibold, design: .monospaced)).kerning(3.5).foregroundColor(palette.textPrimary.color)
                    Text("请确认对方屏幕显示一致的数字并点击「允许」").font(.system(size: 11.5)).foregroundColor(palette.textSecondary.color)
                }
                .frame(maxWidth: .infinity).padding(14)
                .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 10))
            }
        }
    }

    public static func helpDirectoryBody(
        palette: FlxIosPalette,
        onSelect: @escaping (FlxIosPairHelpCategory) -> Void
    ) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("按设备类型查看入网方式与免装子网引导：").font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
            VStack(spacing: 0) {
                ForEach(FlxIosPairHelpCategory.allCases) { cat in
                    Button(action: { onSelect(cat) }) {
                        HStack {
                            Text(cat.titleZh).font(.system(size: 12.5, weight: .medium)).foregroundColor(palette.textPrimary.color)
                            Spacer()
                            Image(systemName: FlxIosMobileUiSpec.collapsedChevronSymbol)
                                .font(.system(size: 11)).foregroundColor(palette.textMuted.color)
                        }
                        .padding(12)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }
            }
            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        }
    }

    public static func guideDetailBody(
        guide: FlxIosPairHelpCategory,
        serverGuideMode: Binding<String>,
        pairLinkFull: String,
        palette: FlxIosPalette,
        onOpenSelfSubnetEdit: (() -> Void)? = nil
    ) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if guide == .server {
                HStack(spacing: 3) {
                    ForEach([("linux", "Linux 命令行"), ("docker", "Docker 容器")], id: \.0) { item in
                        let active = serverGuideMode.wrappedValue == item.0
                        Button(item.1) { serverGuideMode.wrappedValue = item.0 }
                            .font(.system(size: 12.5, weight: active ? .semibold : .regular))
                            .foregroundColor(active ? palette.textPrimary.color : palette.textSecondary.color)
                            .frame(maxWidth: .infinity, minHeight: 30)
                            .background(active ? palette.bgSegActive.color : Color.clear, in: RoundedRectangle(cornerRadius: 6))
                            .buttonStyle(FlxIosPressFeedbackStyle())
                    }
                }
                .padding(3).background(palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 8))
                let cmd = serverGuideMode.wrappedValue == "docker"
                    ? FlxIosPairHelpCategory.dockerCommand(pairLink: pairLinkFull)
                    : FlxIosPairHelpCategory.cliCommand(pairLink: pairLinkFull)
                Text(cmd).font(.system(size: 11, design: .monospaced)).padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
            } else if guide == .router {
                Text(FlxIosPairHelpCategory.routerCommand(pairLink: pairLinkFull))
                    .font(.system(size: 11, design: .monospaced)).padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 8))
            } else if guide == .subnet {
                Text("在同局域网的一台设备上开启共享所在物理内网即可免装直访 NAS、打印机与摄像头。")
                    .font(.system(size: 12.5)).foregroundColor(palette.textSecondary.color)
                if let onOpenSelfSubnetEdit {
                    Button("去开启本机共享", action: onOpenSelfSubnetEdit)
                        .font(.system(size: 12.5, weight: .semibold))
                        .padding(.horizontal, 14).frame(minHeight: 36)
                        .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(palette.accentContrast.color)
                        .buttonStyle(FlxIosPressFeedbackStyle())
                }
            } else {
                Text(guide.titleZh).font(.system(size: 12.5)).foregroundColor(palette.textSecondary.color)
            }
        }
    }
}
#endif
