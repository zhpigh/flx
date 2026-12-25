// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// V1 Settings -> `开放接入` (3 tabs: `接入 | 能力 | 权限`):
/// - `接入`: MCP stdio + HTTP endpoint + per-LAN circle whitelist + client snippets + `flx` CLI examples
/// - `能力`: Search + level filter (`全部 | 读 | 写 | 危`) + all 62 V1 capability toggles (`open_access.acl_set`)
/// - `权限`: 4-level global default permission + per-resource overrides (`open_access.set`)
@MainActor
enum V1OpenAccessSettingsView {
    @inline(never)
    static func view(
        viewModel: AppViewModel,
        localeStore: GlobalLocaleStore,
        palette p: FlxCraftPalette,
        onSaved: @escaping () -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let tabs = OpenAccessTab.allCases
        let curTab = viewModel.v1State.openAccessTab
        let tabBar = flxH3(8,
            flxSegmented(labels: [L("接入"), L("能力"), L("权限")], selected: tabs.firstIndex(of: curTab) ?? 0, palette: p, compact: true) { idx in
                viewModel.v1State.openAccessTab = tabs[idx]; viewModel.v1State.notifyChange()
            },
            flxSpacer(4),
            p.b(L("调用记录"), nil, _bf(26, 10, 22, false, false)) {
                viewModel.selectSettingsSection(.activityLog)
            }
        )
        let body: AnyView
        switch curTab {
        case .connect: body = connectTab(vm: viewModel, loc: localeStore, p: p, onSaved: onSaved)
        case .capabilities: body = capabilitiesTab(vm: viewModel, loc: localeStore, p: p, onSaved: onSaved)
        case .permissions: body = permissionsTab(vm: viewModel, loc: localeStore, p: p, onSaved: onSaved)
        }
        return flxV3(12,
            p.t(L("通过 MCP 与命令行向外部 AI 客户端及终端安全开放 flx 能力，开箱即用。"), _fs(23, 0, 22, 2)),
            tabBar,
            body
        )
    }

    /// Detects the actual installed CLI binary path on this Mac instead of hardcoding `/usr/local/bin/flx`.
    private static func detectedCliPath() -> (displayPath: String, installed: Bool) {
        let fm = FileManager.default
        let homeLocal = NSHomeDirectory() + "/.local/bin/flx"
        if fm.isExecutableFile(atPath: homeLocal) { return ("~/.local/bin/flx", true) }
        if fm.isExecutableFile(atPath: "/usr/local/bin/flx") { return ("/usr/local/bin/flx", true) }
        if fm.isExecutableFile(atPath: "/opt/homebrew/bin/flx") { return ("/opt/homebrew/bin/flx", true) }
        if fm.isExecutableFile(atPath: "/Applications/flx.app/Contents/Helpers/flx") {
            return ("/Applications/flx.app/Contents/Helpers/flx", false)
        }
        return ("/Applications/flx.app/Contents/Helpers/flxctl", false)
    }

    @inline(never)
    private static func connectTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette, onSaved: @escaping () -> Void) -> AnyView {
        let L: (String) -> String = { V1Copy.t(loc, $0) }
        let st = vm.v1State
        let cliProbe = detectedCliPath()
        let cliBin = cliProbe.displayPath
        let cliOn = st.cliInstalled || cliProbe.installed
        let inputBg: Color = p.isDark ? p.inputFill : Color(hex: 0xF4F4F4)
        let portBind = Binding<String>(
            get: { vm.v1State.httpPort },
            set: { vm.v1State.httpPort = $0.filter(\.isNumber); vm.v1State.notifyChange() }
        )
        let timeoutBind = Binding<String>(
            get: { vm.v1State.mcpTimeoutSec },
            set: { vm.v1State.mcpTimeoutSec = $0.filter(\.isNumber); vm.v1State.notifyChange() }
        )

        let circles: [(id: String, label: String)] = vm.wave3031.circles.isEmpty
            ? [("personal", L("默认局域网"))]
            : vm.wave3031.circles.map { ($0.circleId, $0.isPersonal ? L("默认局域网") : $0.displayName) }

        var mcpRows: [AnyView] = [
            flxH3(10,
                flxV2(2, p.t(L("本地直连（stdio）"), _fs(25, 1, 21)), p.t(L("本机 AI 直接拉起进程通信，不开放网络端口，最安全（推荐）"), _fs(22, 0, 23, 2))).flxFillWLead(),
                flxSpacer(4),
                CraftToggleSwitch(isOn: st.stdioEnabled, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: L("本地直连（stdio）")) { next in
                    vm.v1State.stdioEnabled = next; vm.v1State.notifyChange()
                    flxTask { await vm.syncOpenAccessConfig(); onSaved() }
                }
            ).flxPad(14, 11),
            p.div()
        ]

        var httpBlock: [AnyView] = [
            flxH4(8,
                flxV2(2, p.t(L("HTTP 接口"), _fs(25, 1, 21)), p.t(st.httpEnabled ? V1Copy.f(loc, "本机 127.0.0.1:{0} 与已勾选虚拟局域网可访问", st.httpPort) : L("开启后默认允许本机访问，可按虚拟局域网白名单开放"), _fs(22, 0, 23, 2))).flxFillWLead(),
                flxSpacer(4),
                st.httpEnabled
                    ? flxTextField("7891", text: portBind, size: 12, color: p.textPrimary) {
                        flxTask { await vm.syncOpenAccessConfig(); onSaved() }
                    }.flxPadH(9).flxFrame(width: 72, height: 28).craftBoxSurface(fill: inputBg, border: p.borderStrong, radius: 7).ltrTechnicalField()
                    : AnyView(EmptyView()),
                CraftToggleSwitch(isOn: st.httpEnabled, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: L("HTTP 接口")) { next in
                    vm.v1State.httpEnabled = next; vm.v1State.notifyChange()
                    flxTask { await vm.syncOpenAccessConfig(); onSaved() }
                }
            )
        ]
        if st.httpEnabled {
            let chips = circles.map { c -> AnyView in
                let isOn = st.httpLanCircles.contains(c.id)
                let label = c.label
                return _flxPlainBtn(
                    flxH2(5,
                        p.ic(isOn ? "checkmark.square.fill" : "square", _fs(21, 1, isOn ? 25 : 23)),
                        p.t(label, _fs(22, isOn ? 1 : 0, isOn ? 21 : 22))
                    )
                    .flxPad(9, 5)
                    .craftBoxSurface(fill: isOn ? p.cardSurface : .clear, border: isOn ? p.textPrimary : p.cardBorder, radius: 7, lineWidth: 0.5)
                ) {
                    if isOn { vm.v1State.httpLanCircles.remove(c.id) } else { vm.v1State.httpLanCircles.insert(c.id) }
                    vm.v1State.notifyChange()
                    flxTask { await vm.syncOpenAccessConfig(); onSaved() }
                }
            }
            httpBlock.append(
                flxV2(7,
                    p.t(L("按虚拟局域网白名单控制"), _fs(21, 1, 22)),
                    flxHL(6, chips)
                ).flxPad(11, 9).flxFillWLead().flxBg(p, 4, 8)
            )
        }
        mcpRows.append(flxVL(9, httpBlock).flxPad(14, 11))
        mcpRows.append(p.div())
        mcpRows.append(
            flxH3(10,
                flxV2(2, p.t(L("单次调用超时（秒）"), _fs(25, 1, 21)), p.t(L("防止外部 AI 测速或抓包长时间占用连接，0 表示不限时"), _fs(22, 0, 23, 1))).flxFillWLead(),
                flxSpacer(4),
                flxTextField("30", text: timeoutBind, size: 12, color: p.textPrimary) {
                    flxTask { await vm.syncOpenAccessConfig(); onSaved() }
                }.flxPadH(9).flxFrame(width: 72, height: 28).craftBoxSurface(fill: inputBg, border: p.borderStrong, radius: 7).ltrTechnicalField()
            ).flxPad(14, 11)
        )

        let clients = [("claude", "Claude"), ("cursor", "Cursor"), ("codex", "Codex"), ("gemini", "Gemini CLI"), ("orca", "Orca")]
        let clientMenu = flxMenu(clients.map { pair in
            .item(pair.1, icon: st.selectedMcpClient == pair.0 ? "checkmark" : nil) {
                vm.v1State.selectedMcpClient = pair.0; vm.v1State.notifyChange()
            }
        }, label: flxH2(5, p.t(clients.first(where: { $0.0 == st.selectedMcpClient })?.1 ?? "Claude", _fs(23, 1, 21)), p.ic("chevron.down", _fs(17, 2, 23))).flxPadH(10).flxFrame(height: 28).craftBoxSurface(fill: inputBg, border: p.borderStrong, radius: 7), fixed: true)

        let snippet: String = {
            if st.httpEnabled && !st.stdioEnabled {
                return "{\"mcpServers\":{\"flx\":{\"url\":\"http://127.0.0.1:\(st.httpPort)/mcp\"}}}"
            }
            if st.selectedMcpClient == "claude" { return "claude mcp add flx -- \(cliBin) mcp" }
            if st.selectedMcpClient == "gemini" { return "gemini mcp add flx \(cliBin) mcp" }
            if st.selectedMcpClient == "orca" { return "orca bot tools add \"\(cliBin) mcp\"" }
            return "{\"mcpServers\":{\"flx\":{\"command\":\"\(cliBin)\",\"args\":[\"mcp\"]}}}"
        }()

        let snippetCard = flxVL(0, [
            flxH3(8, p.t(L("客户端接入配置"), _fs(24, 1, 21)), flxSpacer(4), clientMenu).flxPad(14, 9),
            p.div(),
            flxH3(8,
                p.m(snippet, _fs(21, 0, 21, 6)).flxFillWLead(),
                flxSpacer(4),
                p.b(L("复制"), "doc.on.doc", _bf(26, 9, 22, false, false)) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(snippet, forType: .string)
                    vm.showToast(L("已复制 MCP 接入配置"), tone: .info, logToRuntime: false)
                }
            ).flxPad(14, 10).flxFillBg(p.cardSecondary)
        ]).craftElevatedCard(palette: p, cornerRadius: 10)

        let cliExamples: [(String, String)] = [
            ("flx status", L("查看代理与组网实时状态")),
            ("flx nodes test", L("并发测试全部节点延迟")),
            ("flx mode set rule", L("切换分流模式（rule / global / direct）"))
        ]
        var cliRows: [AnyView] = [
            flxH3(10,
                flxV2(2,
                    flxH2(6, p.t(L("终端命令 flx"), _fs(25, 1, 21)), p.t(L(cliOn ? "已安装" : "未安装"), _fs(20, 1, cliOn ? 28 : 23)).flxPadH(6).flxFrame(height: 18).flxBg(p, 10, 5)),
                    p.t(L("安装后打开终端即可直接输入 flx 控制代理、测速与组网"), _fs(22, 0, 23, 1))
                ).flxFillWLead(),
                flxSpacer(4),
                p.b(L(cliOn ? "卸载命令" : "安装到终端"), nil, _bf(26, 10, 22, false, false)) {
                    vm.v1State.cliInstalled = !cliOn; vm.v1State.notifyChange()
                    vm.showToast(vm.v1State.cliInstalled ? V1Copy.f(loc, "已启用 {0}", cliBin) : L("已停用终端命令 flx"), tone: .info, logToRuntime: false)
                }
            ).flxPad(14, 11)
        ]
        for (cmd, desc) in cliExamples {
            cliRows.append(p.div())
            cliRows.append(
                flxH4(8,
                    p.m(cmd, _fs(22, 1, 21, 4)).flxPad(8, 3).flxBox(p, 4, 5, 6),
                    p.t(desc, _fs(22, 0, 23, 1)).flxFillWLead(),
                    flxSpacer(4),
                    _flxPlainBtn(p.ic("doc.on.doc", _fs(20, 0, 22)).flxFrame(width: 24, height: 24)) {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(cmd, forType: .string)
                        vm.showToast(V1Copy.f(loc, "已复制：{0}", cmd), tone: .info, logToRuntime: false)
                    }.flxHelp(L("复制命令"))
                ).flxPad(14, 8)
            )
        }

        return flxVL(12, [
            flxV2(6, p.t(L("MCP 接入"), _fs(22, 1, 22)).flxPad(.leading, 2), flxVL(0, mcpRows).craftElevatedCard(palette: p, cornerRadius: 10)),
            snippetCard,
            flxV2(6, p.t(L("命令行接入（CLI）"), _fs(22, 1, 22)).flxPad(.leading, 2), flxVL(0, cliRows).craftElevatedCard(palette: p, cornerRadius: 10))
        ])
    }

    @inline(never)
    private static func capabilitiesTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette, onSaved: @escaping () -> Void) -> AnyView {
        let L: (String) -> String = { V1Copy.t(loc, $0) }
        let allCaps = OpenAccessCatalog.capabilities
        let levels = [("all", L("全部")), ("read", L("读")), ("write", L("写")), ("high", L("危"))]

        return _flxBagState(_FlxBag(i: 0, s0: "", s1: "all", set: ["proxy"])) { bag in
            let searchBind = Binding<String>(get: { bag.wrappedValue.s0 }, set: { bag.wrappedValue.s0 = $0 })
            let lvFilter = bag.wrappedValue.s1
            let q = _flxTrimLow(bag.wrappedValue.s0)
            let enabledCount = allCaps.filter { vm.v1State.capabilityEnabled[$0.id] ?? true }.count

            let capSearchBox = flxH2(6,
                p.ic("magnifyingglass", _fs(22, 0, 23)),
                flxTextField(L("搜索 62 项能力、命令或接口名…"), text: searchBind, size: 12, color: p.textPrimary)
            ).flxPad(10, 6).flxBox(p, 9, 5, 8)
            let capLevelSeg = flxSegmented(labels: levels.map(\.1), selected: levels.firstIndex(where: { $0.0 == lvFilter }) ?? 0, palette: p, compact: true) { idx in
                bag.wrappedValue.s1 = levels[idx].0
            }
            let capToggleAll = p.b(L(enabledCount == allCaps.count ? "全部关闭" : "全部开启"), nil, _bf(26, 9, 22, false, false)) {
                let target = enabledCount != allCaps.count
                for cap in allCaps { vm.v1State.capabilityEnabled[cap.id] = target }
                vm.v1State.notifyChange()
                onSaved()
            }
            let topBar = flxFitH(
                flxH3(8, capSearchBox.flxFlexFrame(minWidth: 160), capLevelSeg.flxNoWrap(), capToggleAll.flxNoWrap()),
                flxV2(8, capSearchBox.flxFlexFrame(maxWidth: .infinity), flxH3(8, capLevelSeg, flxSpacer(4), capToggleAll))
            )

            var groupCards: [AnyView] = []
            for grp in OpenAccessCatalog.groupMeta {
                let items = allCaps.filter { cap in
                    guard cap.groupId == grp.id else { return false }
                    if lvFilter != "all" && cap.level != lvFilter { return false }
                    if q.isEmpty { return true }
                    return _flxLow(cap.title).contains(q) || _flxLow(cap.id).contains(q) || _flxLow(cap.cli).contains(q)
                }
                if items.isEmpty { continue }
                let onInGrp = items.filter { vm.v1State.capabilityEnabled[$0.id] ?? true }.count
                let expanded = !q.isEmpty || lvFilter != "all" || bag.wrappedValue.set.contains(grp.id)
                var rows: [AnyView] = [
                    _flxPlainBtn(
                        flxH4(8,
                            p.t(L(grp.name), _fs(25, 2, 21)),
                            p.n("\(onInGrp)/\(items.count)", _fs(21, 0, 23)),
                            flxSpacer(4),
                            p.ic(expanded ? "chevron.down" : "chevron.right", _fs(19, 2, 23))
                        ).flxPad(14, 10).flxShapeRect()
                    ) {
                        if bag.wrappedValue.set.contains(grp.id) { bag.wrappedValue.set.remove(grp.id) }
                        else { bag.wrappedValue.set.insert(grp.id) }
                    }
                ]
                if expanded {
                    for cap in items {
                        rows.append(p.div())
                        let isOn = vm.v1State.capabilityEnabled[cap.id] ?? true
                        let lvColor: Color = cap.level == "high" ? p.statusRed : (cap.level == "write" ? p.statusAmber : p.textSecondary)
                        let lvText = L(cap.level == "high" ? "危" : (cap.level == "write" ? "写" : "读"))
                        let capDisplayTitle = loc.activeCanonicalLanguageCode.hasPrefix("zh") ? cap.title : cap.id
                        rows.append(
                            flxH4(8,
                                flxV2(2,
                                    p.t(capDisplayTitle, _fs(24, 1, 21, 1)),
                                    p.m("\(cap.cli) · \(cap.id)", _fs(20, 0, 23, 5))
                                ).flxFillWLead(),
                                flxSpacer(4),
                                flxText(lvText, 10.5, .medium, lvColor).flxPadH(6).flxFrame(height: 18).craftBg(lvColor.opacity(0.12), radius: 4),
                                CraftToggleSwitch(isOn: isOn, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: capDisplayTitle) { next in
                                    flxTask { await vm.toggleOpenAccessCapability(id: cap.id, enabled: next); onSaved() }
                                }
                            ).flxPad(14, 8).flxFillBg(p.cardSecondary)
                        )
                    }
                }
                groupCards.append(flxVL(0, rows).craftElevatedCard(palette: p, cornerRadius: 10))
            }

            return flxVL(10, [
                topBar,
                p.n(V1Copy.f(loc, "共 {0} 组能力 · 已开启 {1} / {2} 项", "\(OpenAccessCatalog.groupMeta.count)", "\(enabledCount)", "\(allCaps.count)"), _fs(22, 0, 23)).flxPad(.leading, 2),
                flxVL(8, groupCards)
            ])
        }
    }

    @inline(never)
    private static func permissionsTab(vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette, onSaved: @escaping () -> Void) -> AnyView {
        let L: (String) -> String = { V1Copy.t(loc, $0) }
        let levels: [(OpenAccessPermLevel, String, String)] = [
            (.denyAll, L("禁止"), L("拒绝所有外部 AI/CLI 调用")),
            (.readOnly, L("只读"), L("仅允许查询状态、测速与日志")),
            (.askApproval, L("需批准"), L("写入与高危操作需经本机弹窗批准（推荐）")),
            (.fullAuto, L("自动放行"), L("信任的外部客户端可直接执行已开启能力"))
        ]
        let cur = vm.v1State.globalPerm
        let curDesc = levels.first(where: { $0.0 == cur })?.2 ?? ""
        let permButtons = flxHL(6, levels.map { lv in
            let sel = (lv.0 == cur)
            return _flxPlainBtn(
                p.t(lv.1, _fs(24, sel ? 2 : 0, sel ? 21 : 22))
                    .flxFlexFrame(maxWidth: .infinity).flxFrame(height: 32)
                    .craftBoxSurface(fill: sel ? p.rowSelectedFill : .clear, border: sel ? p.textPrimary : p.cardBorder, radius: 8, lineWidth: 0.5)
            ) {
                vm.v1State.globalPerm = lv.0; vm.v1State.notifyChange()
                flxTask { await vm.syncOpenAccessConfig(); onSaved() }
            }
        })

        let resources = [("subs", L("订阅与节点配置")), ("rules", L("分流规则与规则库")), ("mesh", L("虚拟局域网与配对设备")), ("sys", L("系统代理与虚拟网卡"))]
        let opts = [("inherit", L("跟随全局")), ("deny_all", L("禁止")), ("read_only", L("只读")), ("ask_approval", L("需批准")), ("full_auto", L("自动放行"))]
        var resRows: [AnyView] = []
        for (idx, res) in resources.enumerated() {
            if idx > 0 { resRows.append(p.div()) }
            let val = vm.v1State.resourcePermOverrides[res.0] ?? "inherit"
            let label = opts.first(where: { $0.0 == val })?.1 ?? L("跟随全局")
            let menu = flxMenu(opts.map { o in
                .item(o.1, icon: val == o.0 ? "checkmark" : nil) {
                    vm.v1State.resourcePermOverrides[res.0] = o.0; vm.v1State.notifyChange(); onSaved()
                }
            }, label: flxH2(4, p.t(label, _fs(23, 0, 21)), p.ic("chevron.down", _fs(17, 2, 23))).flxPadH(8).flxFrame(height: 26).flxBox(p, 9, 5, 6), fixed: true)
            resRows.append(flxH3(8, p.t(res.1, _fs(24, 1, 21)), flxSpacer(4), menu).flxPad(14, 10))
        }

        return flxVL(12, [
            flxV2(6,
                p.t(L("全局默认权限"), _fs(22, 1, 22)).flxPad(.leading, 2),
                flxV2(9, permButtons, p.t(curDesc, _fs(22, 0, 23, 2))).flxPad(14, 12).craftElevatedCard(palette: p, cornerRadius: 10)
            ),
            flxV2(6,
                p.t(L("按资源访问控制"), _fs(22, 1, 22)).flxPad(.leading, 2),
                flxVL(0, resRows).craftElevatedCard(palette: p, cornerRadius: 10)
            )
        ])
    }
}
