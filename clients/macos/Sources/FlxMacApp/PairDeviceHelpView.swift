// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// In-modal Connection Help directory & 5 device-category tutorials matching `flx-design.html`.
@MainActor
extension PairDeviceTabsUI {
    static func helpIconKind(_ cat: FlxPairHelpCategory) -> FlxActionIconKind {
        switch cat {
        case .computer: return .devDesktop
        case .phone: return .devPhone
        case .server: return .server
        case .subnet: return .subnet
        case .router: return .router
        }
    }

    @inline(never)
    static func directoryBody(
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onSelect: @escaping (FlxPairHelpCategory) -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        var rows: [AnyView] = []
        for (idx, cat) in FlxPairHelpCategory.allCases.enumerated() {
            if idx > 0 { rows.append(p.div()) }
            rows.append(_flxPlainBtn(
                flxH3(10,
                    pairIconTile(helpIconKind(cat), p.textSecondary, 24, p),
                    p.t(L(cat.titleZh), _fs(24, 1, 21, 2)).flxFillWLead(),
                    flxActionIcon(.chevRight, size: 12, color: p.textTertiary)
                ).flxPad(12, 10).flxShapeRR(0),
                action: { onSelect(cat) }
            ))
        }
        return flxV2(10,
            p.t(L("按设备类型查看入网方式与免装子网引导："), _fs(23, 0, 22, 2)),
            flxVL(0, rows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
        )
    }

    @inline(never)
    static func detailBody(
        category: FlxPairHelpCategory,
        serverMode: String,
        onServerMode: @escaping (String) -> Void,
        lanName: String,
        lanCidr: String,
        pairLinkFull: String,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onCopyCommand: @escaping (String) -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let isDocker = serverMode == "docker"
        let desc: String
        let cmd: String?
        switch category {
        case .computer:
            desc = L("1. 同局域网打开 flx 自动出现在「附近的设备」，点击连接并核对 6 位安全码。\n2. 跨网段可粘贴配对链接或配对短码，自动穿透 NAT 加密直连。")
            cmd = nil
        case .phone:
            desc = L("1. 移动端点击「+ 添加设备 → 扫码」，或同 Wi-Fi 从「附近的设备」直连。\n2. 4G/5G 蜂窝网络下同样支持零 VPS 直连家中电脑与内网。")
            cmd = nil
        case .server:
            desc = L("在服务器终端执行下方已绑定当前局域网配对令牌的一键命令即可静默入网") + " (\(lanName) · \(lanCidr))"
            cmd = isDocker ? FlxPairHelpCategory.dockerCommand(pairLink: pairLinkFull) : FlxPairHelpCategory.cliInstallCommand(pairLink: pairLinkFull)
        case .subnet:
            desc = L("1. 在内网常开设备开启「共享所在物理内网」（如 192.168.1.0/24）。\n2. 其余组网设备即可免装软件直连 NAS、打印机与摄像头。")
            cmd = nil
        case .router:
            desc = L("SSH 登录 OpenWrt / 软路由运行下方命令，即可自动入网并广播整网子网路由。")
            cmd = FlxPairHelpCategory.routerCommand(pairLink: pairLinkFull)
        }
        var items: [AnyView] = []
        if category == .server {
            items.append(flxSegmented(labels: [L("Linux 命令行"), L("Docker 容器")], selected: isDocker ? 1 : 0, palette: p, compact: true) {
                onServerMode($0 == 1 ? "docker" : "linux")
            })
        }
        items.append(p.t(desc, _fs(23, 0, 21, 6)).flxFillWLead().flxPad(12, 11).craftElevatedCard(palette: p, cornerRadius: 10))
        if let cmd {
            items.append(
                flxH2(8,
                    p.m(cmd, _fs(21, 0, 21, 3)).flxFillWLead().ltrTechnicalField(),
                    _flxPlainBtn(pairIconTile(.copy, p.textSecondary, 26, p)) { onCopyCommand(cmd) }
                ).flxPad(11, 9).craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 8, lineWidth: 0.5)
            )
        }
        return flxVL(10, items)
    }

    @inline(never)
    static func pairIconTile(_ icon: FlxActionIconKind, _ color: Color, _ size: CGFloat, _ p: FlxCraftPalette) -> AnyView {
        flxActionIcon(icon, size: size * 0.54, color: color)
            .flxFrame(width: size, height: size)
            .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: size >= 30 ? 8 : 6, lineWidth: 0.5)
    }
}
