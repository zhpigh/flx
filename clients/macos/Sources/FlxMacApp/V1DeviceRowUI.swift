// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Shared V1 device icon tile (with bottom-right corner status dot) and unified 2-line device row
/// used identically across Home Overview Mesh Card, Topology, and `组网` (`V1MeshView`).
extension V1SharedUI {
    /// `32x32` device icon tile with status dot anchored at bottom-right corner (`renderDeviceIconTile`).
    @inline(never)
    static func deviceIconTile(
        symbol: String,
        isOnline: Bool,
        dotColor: Color,
        palette p: FlxCraftPalette,
        tileSize: CGFloat = 32
    ) -> AnyView {
        flxZList(alignment: .bottomTrailing, [
            flxActionIcon(FlxActionIconKind.forDeviceSymbol(symbol), size: tileSize >= 32 ? 16 : 14.5, color: isOnline ? p.textPrimary : p.textTertiary)
                .flxFrame(width: tileSize, height: tileSize)
                .craftBoxSurface(fill: p.cardSecondary, border: p.cardBorder, radius: 8, lineWidth: 0.5),
            Circle()
                .fill(dotColor)
                .overlay { Circle().stroke(p.cardSecondary, lineWidth: 1.5) }
                .flxFrame(width: 6.5, height: 6.5)
                .flxPad(EdgeInsets(top: 0, leading: 0, bottom: 3.5, trailing: 3.5))
        ])
        .flxFrame(width: tileSize, height: tileSize)
    }

    /// Infers crisp OS version badge for device rows matching `flx-design.html`.
    static func inferredOsVersion(name: String, isSelf: Bool) -> String {
        if isSelf { return "macOS 15.3" }
        let low = name.lowercased()
        if low.contains("iphone") { return "iOS 18.2" }
        if low.contains("ipad") { return "iPadOS 18.2" }
        if low.contains("android") || low.contains("pixel") || low.contains("xiaomi") { return "Android 15" }
        if low.contains("win") { return "Windows 11" }
        if low.contains("linux") || low.contains("ubuntu") || low.contains("server") || low.contains("nas") { return "Linux" }
        return "macOS 15.3"
    }

    /// Unified 2-line device row shared by Home Overview Mesh Card and `组网` (`V1MeshView`).
    @MainActor @inline(never)
    static func unifiedDeviceRow(
        icon: String,
        name: String,
        osVersion: String,
        isSelf: Bool,
        badges: [(String, Bool)],
        lanName: String?,
        ip: String,
        linkLabel: String?,
        isOnline: Bool,
        isRelay: Bool,
        throughput: String?,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onCopyIp: @escaping () -> Void,
        onTogglePeer: ((Bool) -> Void)?,
        moreMenu: [FlxMenuItem]? = nil
    ) -> AnyView {
        let dotColor: Color = !isOnline ? p.textTertiary : (isRelay ? p.statusAmber : p.statusGreen)
        let tile = deviceIconTile(symbol: icon, isOnline: isOnline, dotColor: dotColor, palette: p, tileSize: 32)

        var line1: [AnyView] = [
            p.t(name, _fs(26, 1, isOnline ? 21 : 22, 1)),
            p.n(osVersion, _fs(20, 0, 23, 1))
        ]
        if isSelf {
            line1.append(p.t(V1Copy.t(localeStore, "本机"), _fs(19, 0, 22)).flxPadH(5).flxFrame(height: 16).flxBg(p, 10, 4))
        }
        for (txt, isAccent) in badges {
            let fg: Color = isAccent ? p.statusGreen : p.textSecondary
            let bg: Color = isAccent ? p.statusGreen.opacity(p.isDark ? 0.14 : 0.10) : p.chipInactiveFill
            line1.append(flxText(txt, 9.5, .medium, fg).flxPadH(5).flxFrame(height: 16).craftBg(bg, radius: 4))
        }

        var line2: [AnyView] = []
        if let lanName, !lanName.isEmpty {
            line2.append(p.t(lanName, _fs(21, 0, 22, 1)))
            line2.append(p.t("·", _fs(20, 0, 23)))
        }
        line2.append(
            _flxHoverState { hov in
                _flxPlainBtn(
                    p.n(ip, _fs(21, 0, hov ? 21 : 23, 5))
                        .flxPadH(hov ? 3 : 0).craftBg(hov ? p.rowHoverFill : .clear, radius: 4),
                    action: onCopyIp
                )
                .flxHelp(V1Copy.f(localeStore, "点击复制 IP：{0}", ip))
            }
        )
        if let linkLabel, !linkLabel.isEmpty {
            line2.append(p.t("·", _fs(20, 0, 23)))
            let linkColor: Color = !isOnline ? p.textTertiary : (isRelay ? p.statusAmber : p.textSecondary)
            line2.append(flxNumericText(linkLabel, 10.5, .regular, linkColor).flxLineLimit(1))
        }

        let leftBlock = flxH2(10, tile, flxV2(2, flxHL(6, line1), flxHL(5, line2)))
            .flxFillWLead().flxOpacity(isOnline ? 1.0 : 0.58)

        var rightItems: [AnyView] = []
        if isSelf {
            rightItems.append(flxText(V1Copy.t(localeStore, isOnline ? "在线" : "已停用"), 11, .medium, isOnline ? p.statusGreen : p.textTertiary))
        } else {
            if let tp = throughput, isOnline, !tp.isEmpty {
                rightItems.append(flxNumericText(tp, 10.5, .regular, isRelay ? p.statusAmber : p.statusGreen).flxNoWrap().ltrTechnicalField())
            }
            if let onTogglePeer {
                rightItems.append(
                    CraftToggleSwitch(isOn: isOnline, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: name, onToggle: onTogglePeer)
                )
            }
        }
        if let moreMenu, !moreMenu.isEmpty {
            rightItems.append(moreMenuButton(items: moreMenu, palette: p, boxW: 26, boxH: 26, help: V1Copy.t(localeStore, "更多操作")))
        }

        return flxH3(10, leftBlock, flxSpacer(6), flxHL(9, rightItems))
            .flxPad(14, 10)
    }
}
