// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Compact `AnyView`-based UI builders for Wave 44 `sovereign.permissions.v1`
/// and V1 `flx-design.html` 5-item macOS System Permissions layout.
@MainActor
enum FlxPermissionsUI {
    private struct V1PermItem {
        let kind: FlxPermissionKind
        let icon: String
        let name: String
        let desc: String
        let path: String
    }

    private static let v1Items: [V1PermItem] = [
        V1PermItem(
            kind: .networkTakeover,
            icon: "shield",
            name: "网络扩展",
            desc: "创建虚拟网卡并分配局域网 IP，承载设备组网隧道与按应用分流。",
            path: "系统设置 → 通用 → 登录项与扩展 → 网络扩展"
        ),
        V1PermItem(
            kind: .localNetworkMesh,
            icon: "wifi",
            name: "本地网络",
            desc: "在同一 Wi-Fi / 局域网下自动发现设备，实现毫秒级内网直连。",
            path: "系统设置 → 隐私与安全性 → 本地网络 → flx"
        ),
        V1PermItem(
            kind: .launchAtLogin,
            icon: "arrow.triangle.2.circlepath",
            name: "允许在后台",
            desc: "关闭主窗口后保持组网与代理在后台持续运行，不中断连接。",
            path: "系统设置 → 通用 → 登录项与扩展 → 允许在后台"
        ),
        V1PermItem(
            kind: .camera,
            icon: "camera",
            name: "摄像头",
            desc: "扫描订阅链接二维码或另一台设备的配对二维码。",
            path: "系统设置 → 隐私与安全性 → 摄像头 → flx"
        ),
        V1PermItem(
            kind: .notifications,
            icon: "bell",
            name: "通知",
            desc: "新设备首次配对确认、订阅到期及流量预警提醒。",
            path: "系统设置 → 通知 → flx"
        )
    ]

    @inline(never)
    static func settingsSection(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        if viewModel.releaseScope == .v1 {
            return v1SettingsSection(viewModel: viewModel, localeStore: localeStore, palette: palette)
        }
        let center = viewModel.permissionCenter
        let orderedKinds = center.orderedSystemPermissionKinds()
        var rows: [AnyView] = []
        for idx in 0..<orderedKinds.count {
            let kind = orderedKinds[idx]
            if idx > 0 { rows.append(palette.div().flxPadH(16)) }
            let status = center.status(for: kind)
            let ink = status == .enabled ? palette.textPrimary : (status == .notEnabled ? palette.textSecondary : palette.textTertiary)
            let capsule = flxH2(5, status == .enabled ? flxIcon("checkmark", 9.5, .semibold, ink) : CraftStatusDot(color: ink, size: 5.5), flxUi(localeStore, status.labelKey, 11, .medium, ink).flxLineLimit(1)).flxPadH(8).flxFrame(height: 22).craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5)
            var rItems: [AnyView] = [
                flxHList(alignment: .top, spacing: 8, [
                    palette.ic(kind.symbolName, _fs(27, 0, 22)).flxFrame(width: 18).flxPad(.top, 2),
                    flxV2(2, palette.u(localeStore, kind.titleKey, _fs(26, 1, 21, 1)), palette.u(localeStore, kind.descriptionKey, _fs(22, 0, 23, 2)))
                ]),
                flxSpacer(10), capsule
            ]
            if status != .enabled {
                rItems.append(palette.ub(localeStore, _Uk.perm_open_settings) {
                    _ = center.openSystemSettings(for: kind)
                })
            }
            rows.append(flxHL(12, rItems).flxPad(16, 11))
        }
        return flxV2(10, flxSp2(8, palette.u(localeStore, _Uk.perm_section_title, _fs(23, 1, 22)).flxPad(.leading, 4), palette.ub(localeStore, _Uk.perm_recheck, "arrow.clockwise") { viewModel.refreshPermissions() }), flxVC(0, rows).flxCard(palette))
    }

    @inline(never)
    private static func v1SettingsSection(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette p: FlxCraftPalette) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let center = viewModel.permissionCenter
        var rows: [AnyView] = []
        for (idx, item) in v1Items.enumerated() {
            if idx > 0 { rows.append(p.div()) }
            let ok = center.status(for: item.kind) == .enabled
            let name = L(item.name); let desc = L(item.desc); let path = L(item.path)
            let permGlyph: AnyView = item.kind == .networkTakeover
                ? flxDesignIcon(.settingsPermissions, size: 16, color: p.textPrimary)
                : p.ic(item.icon, _fs(28, 0, 21))
            let iconTile = permGlyph
                .flxFrame(width: 32, height: 32)
                .craftBoxSurface(fill: p.cardSecondary, border: p.cardBorder, radius: 8, lineWidth: 0.5)
            let textCol = flxV3(3,
                p.t(name, _fs(26, 1, 21, 1)),
                p.t(desc, _fs(24, 0, 22, 2)),
                p.t(path, _fs(22, 0, 23, 1))
            ).flxFillWLead()

            let trailing: AnyView
            if ok {
                trailing = _flxHoverState { hovered in
                    _flxPlainBtn(
                        flxH2(5,
                            CraftStatusDot(color: p.statusGreen, size: 5.5),
                            flxText(L("已授权"), 12, .medium, p.statusGreen)
                        )
                        .flxFrame(width: 82, height: 28)
                        .craftBoxSurface(fill: hovered ? p.rowHoverFill : p.btnBg, border: p.statusGreen.opacity(p.isDark ? 0.45 : 0.35), radius: 7, lineWidth: 0.5)
                        .flxShapeRR(7)
                    ) {
                        viewModel.refreshPermissions()
                        viewModel.showToast(V1Copy.f(localeStore, "已验证「{0}」权限生效中", name), tone: .success, logToRuntime: false)
                    }
                    .flxHelp(L("点击实测该权限是否真实生效"))
                }
            } else {
                trailing = _flxHoverState { hovered in
                    _flxPlainBtn(
                        flxH2(4,
                            flxText(L("去授权"), 12, .medium, p.chipActiveText),
                            flxIcon("arrow.up.right", 10, .semibold, p.chipActiveText.opacity(0.85))
                        )
                        .flxFrame(width: 82, height: 28)
                        .craftBg(p.chipActiveFill.opacity(hovered ? 0.88 : 1.0), radius: 7)
                        .flxShapeRR(7)
                    ) {
                        _ = center.openSystemSettings(for: item.kind)
                        viewModel.showToast(V1Copy.f(localeStore, "已打开「{0}」", path), tone: .info, logToRuntime: false)
                    }
                    .flxHelp(V1Copy.f(localeStore, "前往：{0}", path))
                }
            }

            rows.append(
                flxH3(12,
                    flxHList(alignment: .top, spacing: 12, [iconTile, textCol]).flxFillWLead(),
                    flxSpacer(4),
                    trailing
                )
                .flxPad(14, 12)
            )
        }

        let headerRow = flxSp2(8,
            p.t(L("仅在使用对应功能时引导开启，启动时不打扰。"), _fs(23, 0, 22, 2)),
            p.b(L("刷新状态"), "arrow.clockwise", _bf(28, 10, 22, false, false)) {
                viewModel.refreshPermissions()
                viewModel.showToast(L("已重新检测全部系统权限状态"), tone: .info, logToRuntime: false)
            }
        )
        let card = flxVL(0, rows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
        let footNote = p.t(L("从系统设置切回 flx 后，权限状态会自动刷新并立即生效。"), _fs(22, 0, 23, 2))
            .flxPad(.leading, 2)
        return flxV3(12, headerRow, card, footNote)
    }

    @inline(never)
    static func explanationBlock(kind: FlxPermissionKind, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        flxV2(10, palette.u(localeStore, kind.descriptionKey, _fs(25, 0, 21, 2)), flxHList(alignment: .top, spacing: 8, [
                palette.ic("lock.shield", _fs(24, 0, 22)).flxPad(.top, 1),
                palette.u(localeStore, kind.privacyKey, _fs(23, 0, 22, 2))
            ]).flxPad(12, 9).flxFillWLead()
            .flxBg(palette, 4, 8))
    }

    @inline(never)
    static func prePromptSheet(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let kind = viewModel.permissionCenter.activePrePrompt else { return AnyView(EmptyView()) }
        let card = flxV4(14, flxH3(10, palette.ic(kind.symbolName, _fs(30, 1, 21)).flxFrame(width: 30, height: 30)
                    .flxBox(palette, 3, 5, 8), palette.u(localeStore, kind.titleKey, _fs(30, 2, 21)).flxTrack(-0.2), flxSpacer()), explanationBlock(kind: kind, palette: palette, localeStore: localeStore), palette.u(localeStore, _Uk.perm_preprompt_optional_note, _fs(22, 0, 23, 2)), flxH3(8, flxSpacer(), palette.ub(localeStore, _Uk.perm_preprompt_later, nil, _bf(30, 14, 24, false, false)) { viewModel.permissionCenter.dismissPrePrompt() }, palette.upb(localeStore, _Uk.perm_preprompt_confirm, nil, _bf(30, 14, 24, false, false)) { viewModel.permissionCenter.confirmPrePrompt() })).flxPad(20).flxFrame(width: 400).flxCard(palette)
        return flxZList(alignment: .center, [
            AnyView(Color.black.opacity(palette.isDark ? 0.55 : 0.22)).flxFill(),
            card
        ])
    }
}
