// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// V1 Settings -> `高级` (2 clean sections: `网络与代理` + `备份与重置`) & `关于`.
@MainActor
enum V1AdvancedAndAboutViews {
    /// V1 Settings -> `通用` (`外观与语言` + `启动与更新`, clean typography without leading row icons).
    @inline(never)
    static func generalSection(
        viewModel: AppViewModel,
        themeController: ThemeController,
        palette p: FlxCraftPalette,
        languagePicker: AnyView,
        onSaved: @escaping () -> Void
    ) -> AnyView {
        let all = ThemePreference.allCases
        let themeSeg = flxSegmented(
            labels: ["跟随系统", "浅色", "深色"],
            selected: all.firstIndex(of: themeController.preference) ?? 0,
            palette: p
        ) { sel in
            flxTask { await viewModel.setThemePreference(all[sel]); onSaved() }
        }
        func row(_ title: String, _ sub: String, _ trailing: AnyView) -> AnyView {
            flxH3(12,
                flxV2(2, p.t(title, _fs(26, 1, 21, 1)), p.t(sub, _fs(23, 0, 22, 1))).flxFillWLead(),
                flxSpacer(4),
                trailing
            ).flxPad(14, 11)
        }
        let appearanceCard = flxVL(0, [
            row("外观", "选择系统、浅色或深色模式", themeSeg),
            p.div(),
            row("语言", "界面语言设置", languagePicker)
        ]).craftElevatedCard(palette: p, cornerRadius: 10)
        var startupRows: [AnyView] = [
            row("开机自动启动", "登录 macOS 时自动在后台启动 flx",
                CraftToggleSwitch(isOn: viewModel.launchAtLoginEnabled, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: "开机自动启动") { next in
                    viewModel.requestLaunchAtLoginFromUI(next)
                    if viewModel.launchAtLoginStatusMessage == nil && viewModel.permissionCenter.activePrePrompt == nil { onSaved() }
                }
            )
        ]
        if let statusMsg = viewModel.launchAtLoginStatusMessage, !statusMsg.isEmpty {
            startupRows.append(flxText(statusMsg, 11, .regular, p.statusAmber).flxPad(EdgeInsets(top: 0, leading: 14, bottom: 10, trailing: 14)).flxWrap())
        }
        startupRows.append(p.div())
        startupRows.append(
            row("自动检查更新", "有新版本可用时在应用内提示更新",
                CraftToggleSwitch(isOn: viewModel.v1State.autoCheckUpdates, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: "自动检查更新") { next in
                    viewModel.v1State.autoCheckUpdates = next
                    viewModel.v1State.notifyChange()
                    onSaved()
                }
            )
        )
        let startupCard = flxVL(0, startupRows).craftElevatedCard(palette: p, cornerRadius: 10)
        return flxV2(14,
            flxV2(6, p.t("外观与语言", _fs(23, 1, 22)).flxPad(.leading, 2), appearanceCard),
            flxV2(6, p.t("启动与更新", _fs(23, 1, 22)).flxPad(.leading, 2), startupCard)
        )
    }

    @inline(never)
    static func advancedSection(
        viewModel: AppViewModel,
        localeStore: GlobalLocaleStore,
        palette p: FlxCraftPalette,
        onSaved: @escaping () -> Void
    ) -> AnyView {
        let takeoverAll = TrafficTakeoverMode.allCases
        let takeoverIdx = takeoverAll.firstIndex(of: viewModel.v1State.trafficTakeover) ?? 1
        let livePortStr = viewModel.resolvedLiveListenPort.map(String.init)
            ?? (viewModel.icebergEffectiveValue(for: "inbound.mixed_port").uint64Value.map(String.init) ?? "7890")
        let dnsOpts = [("auto", "自动（推荐）"), ("doh", "强制加密（DoH）"), ("system", "系统")]

        let inputBg: Color = p.isDark ? p.inputFill : Color(hex: 0xF4F4F4)
        return _flxBagState(_FlxBag(s0: livePortStr, s1: viewModel.v1State.customRelayServer)) { bag in
            let portBind = Binding<String>(get: { bag.wrappedValue.s0 }, set: { bag.wrappedValue.s0 = $0.filter(\.isNumber) })
            let relayBind = Binding<String>(get: { bag.wrappedValue.s1 }, set: { bag.wrappedValue.s1 = $0 })
            let dnsLabel = dnsOpts.first(where: { $0.0 == viewModel.v1State.dnsMode })?.1 ?? "自动（推荐）"
            let dnsMenu = flxMenu(dnsOpts.map { opt in
                .item(opt.1, icon: viewModel.v1State.dnsMode == opt.0 ? "checkmark" : nil) {
                    viewModel.v1State.dnsMode = opt.0; viewModel.v1State.notifyChange(); onSaved()
                }
            }, label: flxH2(5, p.t(dnsLabel, _fs(23, 0, 21)), p.ic("chevron.down", _fs(17, 2, 23))).flxPadH(10).flxFrame(height: 28).craftBoxSurface(fill: inputBg, border: p.borderStrong, radius: 7), fixed: true)

            let networkCard = flxVL(0, [
                flxH3(10,
                    flxV2(2,
                        p.t("流量接管方式", _fs(25, 1, 21)),
                        p.t(viewModel.v1State.trafficTakeover == .systemProxy ? "接管经过系统代理的应用流量" : "接管全部包括不遵循系统代理的应用流量", _fs(22, 0, 23, 1))
                    ).flxFillWLead(),
                    flxSpacer(4),
                    flxSegmented(
                        labels: ["系统代理", "虚拟网卡"],
                        selected: takeoverIdx,
                        helps: ["接管经过系统代理的应用流量", "接管全部包括不遵循系统代理的应用流量"],
                        palette: p,
                        compact: true
                    ) { idx in
                        flxTask { await viewModel.setTrafficTakeoverMode(takeoverAll[idx]); onSaved() }
                    }
                ).flxPad(14, 11),
                p.div(),
                flxH4(8,
                    flxV2(2, p.t("本机代理端口", _fs(25, 1, 21)), p.t("给终端命令行、浏览器插件等手动填写本机代理地址（127.0.0.1:端口）", _fs(22, 0, 23, 1))).flxFillWLead(),
                    flxSpacer(4),
                    flxTextField("7890", text: portBind, size: 12, color: p.textPrimary) {
                        if let portNum = Int(bag.wrappedValue.s0), portNum >= 1024 && portNum <= 65535 {
                            flxTask { await viewModel.requestIcebergSet(key: "inbound.mixed_port", value: .int(Int64(portNum)), reason: "v1 advanced mixed port"); onSaved() }
                        }
                    }.flxPadH(9).flxFrame(width: 74, height: 28).craftBoxSurface(fill: inputBg, border: p.borderStrong, radius: 7).ltrTechnicalField(),
                    p.b("复制", nil, _bf(28, 10, 22, false, false)) {
                        let addr = "http://127.0.0.1:\(bag.wrappedValue.s0)"
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(addr, forType: .string)
                        viewModel.showToast("已复制 \(addr)", tone: .info, logToRuntime: false)
                    }
                ).flxPad(14, 11),
                p.div(),
                flxH3(10,
                    flxV2(2, p.t("允许同 Wi-Fi 未装 flx 的设备经此端口代理", _fs(25, 1, 21)), p.t("供 Switch、PS5、电视等无法安装 flx 的同网设备手填本机 IP 与端口使用", _fs(22, 0, 23, 2))).flxFillWLead(),
                    flxSpacer(4),
                    CraftToggleSwitch(isOn: viewModel.v1State.allowLanProxyShare, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: "允许同 Wi-Fi 设备经此端口代理") { next in
                        viewModel.v1State.allowLanProxyShare = next; viewModel.v1State.notifyChange()
                        flxTask { await viewModel.requestIcebergSet(key: "inbound.allow_lan", value: .bool(next), reason: "v1 allow lan share"); onSaved() }
                    }
                ).flxPad(14, 11),
                p.div(),
                flxH3(10,
                    flxV2(2, p.t("加密域名解析", _fs(25, 1, 21)), p.t("用加密通道查询网址，避免运营商劫持或网页打不开", _fs(22, 0, 23, 1))).flxFillWLead(),
                    flxSpacer(4),
                    dnsMenu
                ).flxPad(14, 11),
                p.div(),
                flxH4(8,
                    flxV2(2, p.t("备用中转服务器", _fs(25, 1, 21)), p.t("两台设备无法直接点对点连通时，改走自建中转节点，留空则自动选择", _fs(22, 0, 23, 1))).flxFillWLead(),
                    flxSpacer(4),
                    flxTextField("留空自动", text: relayBind, size: 12, color: p.textPrimary) {
                        flxTask { await viewModel.saveCustomRelayServer(bag.wrappedValue.s1); onSaved() }
                    }.flxPadH(9).flxFrame(width: 170, height: 28).craftBoxSurface(fill: inputBg, border: p.borderStrong, radius: 7).ltrTechnicalField(),
                    p.bt("保存", nil, _bf(28, 9, 22, false, false)) {
                        await viewModel.saveCustomRelayServer(bag.wrappedValue.s1); onSaved()
                    }
                ).flxPad(14, 11)
            ]).craftElevatedCard(palette: p, cornerRadius: 10)

            let backupCard = flxVL(0, [
                flxH4(8,
                    flxV2(2,
                        p.t("配置加密备份与换机迁移", _fs(25, 1, 21)),
                        p.t(viewModel.v1State.backupStatusNotice ?? "将订阅、规则与组网身份打包为本机 .flxbackup 加密文件，换机一键恢复", _fs(22, 0, 23, 2))
                    ).flxFillWLead(),
                    flxSpacer(4),
                    p.b("导出", nil, _bf(28, 10, 22, false, viewModel.v1State.isBackupBusy)) {
                        let panel = NSSavePanel()
                        panel.nameFieldStringValue = "flx-backup.flxbackup"
                        if panel.runModal() == .OK, let url = panel.url {
                            flxTask { _ = await viewModel.exportEncryptedBackup(to: url.path, passphrase: ""); onSaved() }
                        }
                    },
                    p.b("导入", nil, _bf(28, 10, 22, false, viewModel.v1State.isBackupBusy)) {
                        let panel = NSOpenPanel()
                        panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = false
                        if panel.runModal() == .OK, let url = panel.url {
                            flxTask { _ = await viewModel.importEncryptedBackup(from: url.path, passphrase: ""); onSaved() }
                        }
                    }
                ).flxPad(14, 11),
                p.div(),
                flxH3(10,
                    flxV2(2, p.t("重置偏好设置", _fs(25, 1, 21)), p.t("恢复上方所有默认项，不会删除你的订阅、节点和已配对设备", _fs(22, 0, 23, 1))).flxFillWLead(),
                    flxSpacer(4),
                    p.bt("恢复默认", nil, _bf(28, 12, 22, true, false)) {
                        viewModel.v1State.trafficTakeover = .virtualNic
                        viewModel.v1State.allowLanProxyShare = false
                        viewModel.v1State.dnsMode = "auto"
                        viewModel.v1State.customRelayServer = ""
                        bag.wrappedValue.s0 = "7890"; bag.wrappedValue.s1 = ""
                        viewModel.v1State.notifyChange()
                        await viewModel.requestIcebergResetAll()
                        onSaved()
                    }
                ).flxPad(14, 11)
            ]).craftElevatedCard(palette: p, cornerRadius: 10)

            return flxV3(14,
                p.t("日常使用保持默认即可，仅在给其他软件接代理或特殊网络环境下调整。", _fs(23, 0, 22, 2)),
                flxV2(6, p.t("网络与代理", _fs(22, 1, 22)).flxPad(.leading, 2), networkCard),
                flxV2(6, p.t("备份与重置", _fs(22, 1, 22)).flxPad(.leading, 2), backupCard)
            )
        }
    }

    @inline(never)
    static func aboutSection(
        viewModel: AppViewModel,
        palette p: FlxCraftPalette
    ) -> AnyView {
        let verStatus = viewModel.v1State.aboutUpdateStatus ?? "检查更新"
        let hero = flxVC3(8,
            FlxBrandMark(size: 48, isDark: p.isDark),
            p.t("flx", _fs(36, 2, 21)).flxTrack(-0.3),
            p.t("全平台代理与私密设备组网", _fs(24, 0, 22))
        ).flxFlexFrame(maxWidth: .infinity).flxPad(12, 14)

        let infoCard = flxVL(0, [
            flxH4(8,
                p.t("版本", _fs(24, 0, 22)),
                flxSpacer(4),
                p.m("v1.0.1 (macOS arm64)", _fs(23, 0, 22, 4)),
                p.b(verStatus, nil, _bf(26, 10, 22, false, false)) {
                    viewModel.v1State.aboutUpdateStatus = "已是最新"; viewModel.v1State.notifyChange()
                    viewModel.showToast("当前已是最新版本", tone: .info, logToRuntime: false)
                }
            ).flxPad(14, 11),
            p.div(),
            flxH3(8, p.t("隐私说明", _fs(24, 0, 22)), flxSpacer(4), p.t("本地优先 · 零流量留存", _fs(23, 0, 21))).flxPad(14, 11),
            p.div(),
            flxH3(8, p.t("开源协议", _fs(24, 0, 22)), flxSpacer(4), p.m("Apache-2.0", _fs(23, 0, 21, 4))).flxPad(14, 11),
            p.div(),
            flxH3(8,
                p.t("项目主页", _fs(24, 0, 22)),
                flxSpacer(4),
                _flxPlainBtn(
                    flxH2(6, _githubMonochromeMark(size: 14, color: p.textPrimary), p.t("GitHub ↗", _fs(23, 1, 21)))
                ) {
                    if let url = URL(string: "https://github.com/zhpigh/flx") { NSWorkspace.shared.open(url) }
                }
            ).flxPad(14, 11),
            p.div(),
            flxH3(8,
                p.t("问题反馈", _fs(24, 0, 22)),
                flxSpacer(4),
                p.b("提交反馈", nil, _bf(26, 10, 22, false, false)) {
                    viewModel.openFeedbackSheet(fromPendingCrash: false)
                }
            ).flxPad(14, 11)
        ]).craftElevatedCard(palette: p, cornerRadius: 10)

        return flxV2(12, hero, infoCard)
    }

    /// Pure-monochrome GitHub Octocat vector mark (16x16 viewBox scaled cleanly).
    @inline(never)
    private static func _githubMonochromeMark(size: CGFloat, color: Color) -> AnyView {
        AnyView(
            Canvas { ctx, sz in
                let s = min(sz.width, sz.height) / 16.0
                var path = Path()
                path.move(to: CGPoint(x: 8.0 * s, y: 0.2 * s))
                path.addCurve(to: CGPoint(x: 0.0 * s, y: 8.2 * s), control1: CGPoint(x: 3.58 * s, y: 0.2 * s), control2: CGPoint(x: 0.0 * s, y: 3.78 * s))
                path.addCurve(to: CGPoint(x: 5.47 * s, y: 15.79 * s), control1: CGPoint(x: 0.0 * s, y: 11.74 * s), control2: CGPoint(x: 2.29 * s, y: 14.73 * s))
                path.addCurve(to: CGPoint(x: 6.0 * s, y: 15.27 * s), control1: CGPoint(x: 5.87 * s, y: 15.86 * s), control2: CGPoint(x: 6.0 * s, y: 15.62 * s))
                path.addLine(to: CGPoint(x: 6.0 * s, y: 13.57 * s))
                path.addCurve(to: CGPoint(x: 2.75 * s, y: 12.71 * s), control1: CGPoint(x: 3.78 * s, y: 14.05 * s), control2: CGPoint(x: 3.31 * s, y: 12.63 * s))
                path.addCurve(to: CGPoint(x: 1.86 * s, y: 11.55 * s), control1: CGPoint(x: 2.38 * s, y: 11.79 * s), control2: CGPoint(x: 1.86 * s, y: 11.55 * s))
                path.addCurve(to: CGPoint(x: 2.02 * s, y: 11.39 * s), control1: CGPoint(x: 1.13 * s, y: 11.05 * s), control2: CGPoint(x: 1.92 * s, y: 11.39 * s))
                path.addCurve(to: CGPoint(x: 3.32 * s, y: 12.27 * s), control1: CGPoint(x: 2.82 * s, y: 11.45 * s), control2: CGPoint(x: 3.24 * s, y: 12.22 * s))
                path.addCurve(to: CGPoint(x: 6.05 * s, y: 12.82 * s), control1: CGPoint(x: 4.04 * s, y: 13.5 * s), control2: CGPoint(x: 5.21 * s, y: 13.15 * s))
                path.addCurve(to: CGPoint(x: 6.66 * s, y: 11.69 * s), control1: CGPoint(x: 6.13 * s, y: 12.3 * s), control2: CGPoint(x: 6.34 * s, y: 11.94 * s))
                path.addCurve(to: CGPoint(x: 3.01 * s, y: 7.73 * s), control1: CGPoint(x: 4.89 * s, y: 11.49 * s), control2: CGPoint(x: 3.01 * s, y: 10.8 * s))
                path.addCurve(to: CGPoint(x: 3.84 * s, y: 5.58 * s), control1: CGPoint(x: 3.01 * s, y: 6.84 * s), control2: CGPoint(x: 3.33 * s, y: 6.12 * s))
                path.addCurve(to: CGPoint(x: 3.92 * s, y: 3.45 * s), control1: CGPoint(x: 3.76 * s, y: 5.38 * s), control2: CGPoint(x: 3.48 * s, y: 4.56 * s))
                path.addCurve(to: CGPoint(x: 6.12 * s, y: 4.28 * s), control1: CGPoint(x: 4.6 * s, y: 3.24 * s), control2: CGPoint(x: 6.12 * s, y: 4.28 * s))
                path.addCurve(to: CGPoint(x: 9.88 * s, y: 4.28 * s), control1: CGPoint(x: 7.36 * s, y: 3.94 * s), control2: CGPoint(x: 8.64 * s, y: 3.94 * s))
                path.addCurve(to: CGPoint(x: 12.08 * s, y: 3.45 * s), control1: CGPoint(x: 9.88 * s, y: 4.28 * s), control2: CGPoint(x: 11.4 * s, y: 3.24 * s))
                path.addCurve(to: CGPoint(x: 12.16 * s, y: 5.58 * s), control1: CGPoint(x: 12.52 * s, y: 4.56 * s), control2: CGPoint(x: 12.24 * s, y: 5.38 * s))
                path.addCurve(to: CGPoint(x: 12.99 * s, y: 7.73 * s), control1: CGPoint(x: 12.67 * s, y: 6.12 * s), control2: CGPoint(x: 12.99 * s, y: 6.84 * s))
                path.addCurve(to: CGPoint(x: 9.33 * s, y: 11.69 * s), control1: CGPoint(x: 12.99 * s, y: 10.81 * s), control2: CGPoint(x: 11.11 * s, y: 11.48 * s))
                path.addCurve(to: CGPoint(x: 10.0 * s, y: 13.17 * s), control1: CGPoint(x: 9.72 * s, y: 12.02 * s), control2: CGPoint(x: 10.0 * s, y: 12.66 * s))
                path.addLine(to: CGPoint(x: 10.0 * s, y: 15.27 * s))
                path.addCurve(to: CGPoint(x: 10.53 * s, y: 15.79 * s), control1: CGPoint(x: 10.0 * s, y: 15.62 * s), control2: CGPoint(x: 10.13 * s, y: 15.86 * s))
                path.addCurve(to: CGPoint(x: 16.0 * s, y: 8.2 * s), control1: CGPoint(x: 13.71 * s, y: 14.73 * s), control2: CGPoint(x: 16.0 * s, y: 11.74 * s))
                path.addCurve(to: CGPoint(x: 8.0 * s, y: 0.2 * s), control1: CGPoint(x: 16.0 * s, y: 3.78 * s), control2: CGPoint(x: 12.42 * s, y: 0.2 * s))
                path.closeSubpath()
                ctx.fill(path, with: .color(color))
            }
            .frame(width: size, height: size)
        )
    }
}
