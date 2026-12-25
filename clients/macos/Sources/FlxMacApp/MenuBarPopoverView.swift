// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// V1 aligned `320 pt` macOS `MenuBarExtra` popover matching `flx-design.html` (`MAC-04/05/20`):
/// - Top bar: `flx` brand + `打开主窗口`, `设置`, `退出` (NO AI button in V1!)
/// - Card 1 (`代理`): master switch, live speed, `[规则 | 全局 | 直连]` + inline Rule Group dropdown,
///   expandable 4-dim Exit picker (`节点/订阅/地区/协议` + search + strategy), and `接管方式: [系统代理 | 虚拟网卡]`
/// - Card 2 (`组网`): Scene 0 primary `+ 添加` + `尚未连接其他设备`; active multi-LAN switcher pills,
///   per-LAN toggle, self device row + peer rows with 32x32 icon tiles & `0.5pt` hairlines
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    @State private var isNodesExpanded: Bool = false
    @State private var isMeshExpanded: Bool = true
    @State private var selectedLanId: String = "personal"
    @State private var copyToastText: String? = nil

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var currentMode: RoutingMode { viewModel.status?.mode ?? .rule }

    var body: AnyView {
        let p = palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        let header = flxH5(6,
            FlxBrandMark(size: 18, isDark: p.isDark),
            p.t("flx", _fs(26, 2, 21)).flxTrack(-0.2),
            flxSpacer(4),
            flxH3(3,
                _flxHoverState { hov in
                    _flxPlainBtn(p.ic("arrow.up.right.square", _fs(25, 1, hov ? 21 : 22)).flxFrame(width: 26, height: 26).craftBg(hov ? p.rowHoverFill : .clear, radius: 6)) {
                        viewModel.closePushedSettings(); openMainWindow()
                    }.flxHelp(V1Copy.t(localeStore, "打开主窗口"))
                },
                _flxHoverState { hov in
                    _flxPlainBtn(flxDesignIcon(.navSettings, size: 16, color: hov ? p.textPrimary : p.textSecondary).flxFrame(width: 26, height: 26).craftBg(hov ? p.rowHoverFill : .clear, radius: 6)) {
                        viewModel.openSettings(section: .general); openMainWindow()
                    }.flxHelp(V1Copy.t(localeStore, "设置"))
                },
                _flxHoverState { hov in
                    _flxPlainBtn(p.ic("power", _fs(25, 1, hov ? 21 : 22)).flxFrame(width: 26, height: 26).craftBg(hov ? p.rowHoverFill : .clear, radius: 6)) {
                        NSApp.terminate(nil)
                    }.flxHelp(V1Copy.t(localeStore, "退出"))
                }
            ),
            AnyView(EmptyView())
        ).flxPad(12, 8).flxFillBg(p.cardSurface)

        let footer = flxH3(8,
            _flxHoverState { hov in
                _flxPlainBtn(
                    p.t(V1Copy.t(localeStore, "打开主窗口"), _fs(23, 1, hov ? 21 : 22, 1))
                        .flxPadH(8).flxFrame(height: 24)
                        .craftBg(hov ? p.rowHoverFill : .clear, radius: 6)
                        .flxShapeRR(6)
                ) {
                    viewModel.closePushedSettings(); openMainWindow()
                }
            },
            flxSpacer(4),
            flxThemeSegmentedPill(
                selected: themeController.preference,
                palette: p,
                localeStore: localeStore,
                buttonHeight: 22
            ) { pref in
                flxTask { await viewModel.setThemePreference(pref) }
            }.flxFrame(width: 92)
        ).flxPad(12, 8).flxFillBg(p.rail)

        return AnyView(
            flxVList(alignment: .leading, spacing: 0, [
                header,
                p.div(),
                flxScroll(.vertical, indicators: false, flxV2(8, proxyCard(p), meshCard(p)).flxPad(10)),
                p.div(),
                footer
            ])
            .flxOverlay(alignment: .bottom, copyToastText.map { msg in
                flxText(msg, 11.5, .medium, Color(hex: 0xF5F5F5))
                    .flxLineLimit(1)
                    .flxPad(12, 6)
                    .craftBoxSurface(fill: Color(hex: p.isDark ? 0x262626 : 0x1A1A1A), border: p.isDark ? Color.white.opacity(0.16) : .clear, radius: 999, lineWidth: p.isDark ? 0.5 : 0)
                    .flxPad(.bottom, 48)
            } ?? AnyView(EmptyView()))
            .flxFrame(width: 320).flxFillBg(p.popoverSurface)
            .environment(\.layoutDirection, layoutDir)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
            .tint(p.accent)
            .flxOnAppearTask {
                await viewModel.refreshIfChanged()
                if viewModel.isSysProxyEnabled { await viewModel.fetchTrafficStats() }
            }
        )
    }

    private func proxyCard(_ p: FlxCraftPalette) -> AnyView {
        let isConnected = viewModel.isProtectedActive
        let hasNodes = !viewModel.routableUserNodes.isEmpty
        let modes = RoutingMode.allCases
        let modeIdx = modes.firstIndex(of: currentMode) ?? 0
        let takeoverAll = TrafficTakeoverMode.allCases
        let takeoverIdx = takeoverAll.firstIndex(of: viewModel.v1State.trafficTakeover) ?? 1

        var topTitleItems: [AnyView] = [p.t(V1Copy.t(localeStore, "代理"), _fs(25, 2, 21))]
        if isConnected {
            topTitleItems.append(
                p.n("↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps)) · ↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps))", _fs(20, 0, 23, 5))
            )
        }
        let subtitle = hasNodes
            ? (isConnected ? V1Copy.f(localeStore, "已开启 · {0}", localeStore.ui("home.mode.\(currentMode.rawValue)")) : V1Copy.t(localeStore, "已关闭 · 系统直连"))
            : V1Copy.t(localeStore, "尚未添加订阅或节点")

        let primaryAddBtn: (@escaping () -> Void) -> AnyView = { act in
            _flxPlainBtn(
                flxH2(4, flxActionIcon(.plus, size: 11.5, color: p.textOnAccent), flxText(V1Copy.t(localeStore, "添加"), 11.5, .medium, p.textOnAccent))
                    .flxPadH(9).flxFrame(height: 24)
                    .craftBg(p.accent, radius: 6).flxShapeRR(6),
                action: act
            )
        }
        let w2b = viewModel.v1State.wave2b
        let ruleGrpRow: AnyView = {
            guard hasNodes && currentMode == .rule else { return p.t(subtitle, _fs(20, 0, 23, 1)) }
            let grpName = w2b.activeGroupDisplayName(defaultLabel: V1Copy.t(localeStore, "默认规则"))
            var entries: [V1PopEntry] = [
                .item(title: V1Copy.t(localeStore, "默认规则"), selected: w2b.activeRuleGroupId == "default", showCheck: true) {
                    w2b.activeRuleGroupId = "default"; viewModel.v1State.isDefaultRuleGroupActive = true; viewModel.v1State.notifyChange()
                }
            ]
            for g in w2b.customRuleGroups {
                entries.append(.item(title: g.name, selected: w2b.activeRuleGroupId == g.id, showCheck: true) {
                    w2b.activeRuleGroupId = g.id; viewModel.v1State.isDefaultRuleGroupActive = false; viewModel.v1State.notifyChange()
                })
            }
            return flxH2(4,
                p.t(subtitle, _fs(20, 0, 23, 1)),
                v1PopMenuButton(entries: entries, palette: p, minWidth: 136, accessibilityLabel: grpName) { _ in
                    flxH2(2, p.t("· " + grpName, _fs(20, 1, 22, 1)), flxActionIcon(.chevDown, size: 9.5, color: p.textTertiary))
                }
            )
        }()

        var rows: [AnyView] = [
            flxH4(8,
                flxDesignIcon(.navProxy, size: 15, color: isConnected ? p.statusGreen : p.textSecondary).flxFrame(width: 24, height: 24).flxBox(p, 4, 5, 6),
                flxV2(1, flxHL(6, topTitleItems), ruleGrpRow).flxFillWLead(),
                flxSpacer(4),
                hasNodes
                    ? CraftToggleSwitch(isOn: viewModel.isSysProxyEnabled, activeColor: p.accent, palette: p, compact: true, disabled: viewModel.isTogglingSysProxy) { next in
                        viewModel.requestMasterSwitchFromUI(next)
                        if viewModel.permissionCenter.activePrePrompt != nil { openMainWindow() }
                    }
                    : primaryAddBtn { viewModel.isAddSheetPresented = true; openMainWindow() }
            )
        ]

        if hasNodes {
            rows.append(flxSegmented(
                labels: [V1Copy.t(localeStore, "规则"), V1Copy.t(localeStore, "全局"), V1Copy.t(localeStore, "直连")],
                selected: modeIdx,
                palette: p,
                compact: true,
                equalWidth: true
            ) { idx in flxTask { await viewModel.setMode(modes[idx]) } })

            rows.append(p.div())

            let activeNode = viewModel.effectiveDefaultExitNode
            let activeLabel = isConnected ? viewModel.homeExitDisplayName() : V1Copy.t(localeStore, "已关闭（开启代理后生效）")
            let latStr: String = {
                guard isConnected, let n = activeNode, !n.isBuiltin else { return "" }
                return latencyText(for: viewModel.latencyDisplay(for: n), localeStore: localeStore)
            }()
            rows.append(
                flxH4(6,
                    _flxPlainBtn(
                        flxV2(1,
                            p.t(V1Copy.t(localeStore, "出口节点"), _fs(20, 0, 23)),
                            p.t(activeLabel, _fs(23, 1, 21, 1))
                        ).flxFillWLead().flxShapeRect()
                    ) { isNodesExpanded.toggle() },
                    flxSpacer(4),
                    latStr.isEmpty ? AnyView(EmptyView()) : p.n(latStr, _fs(21, 0, 22, 4)),
                    flxH3(2,
                        _flxPlainTask(p.ic("speedometer", _fs(21, 0, 22)).flxFrame(width: 22, height: 22)) {
                            await viewModel.testLatency()
                        }.flxHelp(V1Copy.t(localeStore, "全部测速")),
                        _flxPlainTask(p.ic("arrow.clockwise", _fs(21, 0, 22)).flxFrame(width: 22, height: 22)) {
                            await viewModel.refreshAllSubscriptions()
                        }.flxHelp(V1Copy.t(localeStore, "全部刷新")),
                        _flxPlainBtn(p.ic(isNodesExpanded ? "chevron.down" : "chevron.right", _fs(18, 1, 23)).flxFrame(width: 20, height: 20)) {
                            isNodesExpanded.toggle()
                        }.flxHelp(V1Copy.t(localeStore, isNodesExpanded ? "收起" : "展开"))
                    )
                )
            )

            if isNodesExpanded {
                rows.append(v1UnifiedExitPickerContent(
                    viewModel: viewModel, palette: p, localeStore: localeStore, showStrategy: true,
                    onPicked: { isNodesExpanded = false }
                ))
            }

            rows.append(p.div())
            rows.append(
                flxV2(6,
                    p.t(V1Copy.t(localeStore, "接管方式"), _fs(22, 1, 22)).flxLineLimit(1, trunc: .tail),
                    flxSegmented(
                        labels: [V1Copy.t(localeStore, "系统代理"), V1Copy.t(localeStore, "虚拟网卡")],
                        selected: takeoverIdx,
                        helps: [V1Copy.t(localeStore, "接管经过系统代理的应用流量"), V1Copy.t(localeStore, "接管全部包括不遵循系统代理的应用流量")],
                        palette: p,
                        compact: true,
                        equalWidth: true
                    ) { idx in
                        flxTask { await viewModel.setTrafficTakeoverMode(takeoverAll[idx]) }
                    }.flxOpacity(isConnected ? 1.0 : 0.5)
                )
            )
        }
        return flxVL(8, rows).flxPad(11, 10).craftElevatedCard(palette: p, cornerRadius: 10)
    }

    private func meshCard(_ p: FlxCraftPalette) -> AnyView {
        let circles = viewModel.wave3031.circles
        let peers = viewModel.activeCircleMeshDevices
        let activeLanId = circles.first(where: { $0.circleId == selectedLanId })?.circleId ?? circles.first?.circleId ?? "personal"
        let lanOn = !viewModel.v1State.lanDisabledIds.contains(activeLanId)
        let onlineCount = lanOn ? (peers.filter(\.isConnected).count + 1) : 0
        let totalCount = peers.count + 1
        let sub = peers.isEmpty
            ? V1Copy.t(localeStore, "尚未连接其他设备")
            : V1Copy.f(localeStore, "{0} 个局域网 · {1}/{2} 在线", "\(max(1, circles.count))", "\(onlineCount)", "\(totalCount)")

        let meshAddBtn: AnyView = _flxPlainBtn(
            flxH2(4, flxActionIcon(.plus, size: 11.5, color: p.textOnAccent), flxText(V1Copy.t(localeStore, "添加"), 11.5, .medium, p.textOnAccent))
                .flxPadH(9).flxFrame(height: 24)
                .craftBg(p.accent, radius: 6).flxShapeRR(6)
        ) {
            viewModel.openPairModal(shareTab: false); openMainWindow()
        }

        var rows: [AnyView] = [
            flxH4(8,
                flxDesignIcon(.navMesh, size: 15, color: peers.isEmpty ? p.textSecondary : p.statusGreen).flxFrame(width: 24, height: 24).flxBox(p, 4, 5, 6),
                _flxPlainBtn(flxV2(1, p.t(V1Copy.t(localeStore, "组网"), _fs(25, 2, 21)), p.t(sub, _fs(20, 0, 23, 1))).flxFillWLead().flxShapeRect()) {
                    if !peers.isEmpty { isMeshExpanded.toggle() }
                },
                flxSpacer(4),
                peers.isEmpty
                    ? meshAddBtn
                    : flxH2(4,
                        CraftToggleSwitch(isOn: lanOn, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: V1Copy.t(localeStore, "默认局域网")) { next in
                            if next { viewModel.v1State.lanDisabledIds.remove(activeLanId) }
                            else { viewModel.v1State.lanDisabledIds.insert(activeLanId) }
                            viewModel.v1State.notifyChange()
                        },
                        _flxPlainBtn(p.ic(isMeshExpanded ? "chevron.down" : "chevron.right", _fs(18, 1, 23)).flxFrame(width: 20, height: 20)) {
                            isMeshExpanded.toggle()
                        }.flxHelp(V1Copy.t(localeStore, isMeshExpanded ? "收起" : "展开"))
                    )
            )
        ]

        if !peers.isEmpty && isMeshExpanded {
            if circles.count > 1 {
                let pills = circles.map { c -> AnyView in
                    let sel = c.circleId == activeLanId
                    let lbl = c.isPersonal ? V1Copy.t(localeStore, "默认局域网") : c.displayName
                    return _flxPlainBtn(
                        p.t(lbl, _fs(20, sel ? 2 : 0, sel ? 27 : 22, 1))
                            .flxPadH(8).flxFrame(height: 20)
                            .craftBg(sel ? p.chipActiveFill : p.chipInactiveFill, radius: 999)
                    ) { selectedLanId = c.circleId }
                }
                rows.append(flxScroll(.horizontal, indicators: false, flxHL(5, pills)))
            }

            let copyIp: (String) -> Void = { ip in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(ip, forType: .string)
                let msg = V1Copy.f(localeStore, "已复制 IP：{0}", ip)
                copyToastText = msg
                flxTask {
                    try? await Task.sleep(nanoseconds: 1_800_000_000)
                    if copyToastText == msg { copyToastText = nil }
                }
            }

            // Self device row with 32x32 icon tile
            let selfIp = viewModel.v1State.selfVirtualIp
            rows.append(p.div())
            rows.append(
                flxH4(8,
                    V1SharedUI.deviceIconTile(symbol: "laptopcomputer", isOnline: lanOn, dotColor: lanOn ? p.statusGreen : p.textTertiary, palette: p, tileSize: 32),
                    flxV2(1,
                        flxH2(4, p.t(viewModel.v1State.selfDeviceName, _fs(23, 1, 21, 1)), p.t(V1Copy.t(localeStore, "本机"), _fs(18, 0, 22)).flxPadH(5).flxFrame(height: 16).flxBg(p, 10, 4)),
                        _flxPlainBtn(p.n(selfIp, _fs(20, 0, 23, 4))) { copyIp(selfIp) }
                    ).flxFillWLead(),
                    flxSpacer(4),
                    p.t(V1Copy.t(localeStore, lanOn ? "在线" : "已停用"), _fs(20, 1, lanOn ? 28 : 23))
                ).flxPad(2, 3)
            )

            for dev in peers.prefix(5) {
                rows.append(p.div())
                let ip = dev.virtualIp.isEmpty ? "100.64.1.2" : dev.virtualIp
                let isOn = dev.isConnected && lanOn
                rows.append(
                    flxH4(8,
                        V1SharedUI.deviceIconTile(symbol: DevicesDisplayHelper.symbol(for: dev.name), isOnline: isOn, dotColor: isOn ? p.statusGreen : p.textTertiary, palette: p, tileSize: 32),
                        flxV2(1,
                            p.t(dev.name, _fs(23, 0, 21, 1)),
                            _flxPlainBtn(p.n(ip, _fs(20, 0, 23, 4))) { copyIp(ip) }
                        ).flxFillWLead(),
                        flxSpacer(4),
                        CraftToggleSwitch(isOn: dev.isConnected, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: dev.name) { next in
                            flxTask {
                                if next { _ = await viewModel.reconnectTrustedPeer(peerId: dev.id) }
                                else { _ = await viewModel.disconnectTrustedPeer(peerId: dev.id) }
                            }
                        }
                    ).flxPad(2, 3)
                )
            }
        }
        return flxVL(7, rows).flxPad(11, 10).craftElevatedCard(palette: p, cornerRadius: 10)
    }
}
