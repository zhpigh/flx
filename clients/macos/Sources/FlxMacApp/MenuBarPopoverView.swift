// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// V1 aligned `304 pt` macOS `MenuBarExtra` popover matching `flx-design.html`:
/// - Top bar: `flx` brand + `打开主窗口`, `设置`, `退出` (NO AI button in V1!)
/// - Card 1 (`代理`): master switch, live speed, `[规则 | 全局 | 直连]`, collapsible Exit picker,
///   and `接管方式: [系统代理 | 虚拟网卡]` (hiding V2 Live Connections & AI banner)
/// - Card 2 (`组网`): online count, `配对` button, circle toggle, and device rows with `0.5pt` hairlines
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    @State private var isNodesExpanded: Bool = false
    @State private var isMeshExpanded: Bool = true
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
                p.t(msg, _fs(21, 1, 21, 1))
                    .flxPad(10, 6)
                    .craftBoxSurface(fill: p.cardSurface, border: p.borderStrong, radius: 7, lineWidth: 0.5)
                    .flxPad(.bottom, 48)
            } ?? AnyView(EmptyView()))
            .flxFrame(width: 332).flxFillBg(p.popoverSurface)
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

        var rows: [AnyView] = [
            flxH4(8,
                flxDesignIcon(.navProxy, size: 15, color: isConnected ? p.statusGreen : p.textSecondary).flxFrame(width: 24, height: 24).flxBox(p, 4, 5, 6),
                flxV2(1, flxHL(6, topTitleItems), p.t(subtitle, _fs(20, 0, 23, 1))).flxFillWLead(),
                flxSpacer(4),
                hasNodes
                    ? CraftToggleSwitch(isOn: viewModel.isSysProxyEnabled, activeColor: p.accent, palette: p, compact: true, disabled: viewModel.isTogglingSysProxy) { next in
                        viewModel.requestMasterSwitchFromUI(next)
                        if viewModel.permissionCenter.activePrePrompt != nil { openMainWindow() }
                    }
                    : p.pb(V1Copy.t(localeStore, "+ 添加"), nil, _bf(24, 9, 21, false, false)) {
                        viewModel.isAddSheetPresented = true; openMainWindow()
                    }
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
                        _flxPlainBtn(p.ic(isNodesExpanded ? "chevron.down" : "chevron.right", _fs(18, 2, 23)).flxFrame(width: 20, height: 20)) {
                            isNodesExpanded.toggle()
                        }.flxHelp(V1Copy.t(localeStore, isNodesExpanded ? "收起" : "展开"))
                    )
                )
            )

            if isNodesExpanded {
                let pickRows = viewModel.quickSwitchNodes.prefix(6).map { node in
                    MenuBarNodeRow(
                        node: node,
                        isSelected: viewModel.status?.selectedOutbound == node.name,
                        latencyDisplay: viewModel.latencyDisplay(for: node),
                        palette: p,
                        localeStore: localeStore,
                        onSelect: { flxTask { await viewModel.selectNode(node.name) }; isNodesExpanded = false }
                    )
                }
                rows.append(flxVC(2, pickRows))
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
        let peers = viewModel.activeCircleMeshDevices
        let onlineCount = peers.filter(\.isConnected).count + 1
        let totalCount = peers.count + 1
        let sub = peers.isEmpty
            ? V1Copy.t(localeStore, "尚未配对其他设备")
            : V1Copy.f(localeStore, "{0} 个局域网 · {1}/{2} 在线", "\(max(1, viewModel.wave3031.circles.count))", "\(onlineCount)", "\(totalCount)")

        var rows: [AnyView] = [
            flxH4(8,
                flxDesignIcon(.navMesh, size: 15, color: peers.isEmpty ? p.textSecondary : p.statusGreen).flxFrame(width: 24, height: 24).flxBox(p, 4, 5, 6),
                _flxPlainBtn(flxV2(1, p.t(V1Copy.t(localeStore, "组网"), _fs(25, 2, 21)), p.t(sub, _fs(20, 0, 23, 1))).flxFillWLead().flxShapeRect()) {
                    if !peers.isEmpty { isMeshExpanded.toggle() }
                },
                flxSpacer(4),
                flxH2(4,
                    p.b(V1Copy.t(localeStore, "配对"), nil, _bf(22, 8, 21, false, false)) {
                        viewModel.openQuickPairSheet(joinMode: false); openMainWindow()
                    },
                    peers.isEmpty ? AnyView(EmptyView()) : _flxPlainBtn(p.ic(isMeshExpanded ? "chevron.down" : "chevron.right", _fs(18, 2, 23)).flxFrame(width: 20, height: 20)) {
                        isMeshExpanded.toggle()
                    }.flxHelp(V1Copy.t(localeStore, isMeshExpanded ? "收起" : "展开"))
                )
            )
        ]

        if !peers.isEmpty && isMeshExpanded {
            for dev in peers.prefix(5) {
                rows.append(p.div())
                let ip = dev.virtualIp.isEmpty ? "100.64.1.2" : dev.virtualIp
                rows.append(
                    flxH4(6,
                        CraftStatusDot(color: dev.isConnected ? p.statusGreen : p.textTertiary, size: 5.5),
                        p.t(dev.name, _fs(23, 0, 21, 1)).flxFillWLead(),
                        _flxPlainBtn(p.n(ip, _fs(20, 0, 23, 4))) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(ip, forType: .string)
                            let msg = V1Copy.f(localeStore, "已复制 IP：{0}", ip)
                            copyToastText = msg
                            flxTask {
                                try? await Task.sleep(nanoseconds: 1_800_000_000)
                                if copyToastText == msg { copyToastText = nil }
                            }
                        }.flxHelp(V1Copy.f(localeStore, "点击复制 IP：{0}", ip)),
                        CraftToggleSwitch(isOn: dev.isConnected, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: dev.name) { next in
                            flxTask {
                                if next { _ = await viewModel.reconnectTrustedPeer(peerId: dev.id) }
                                else { _ = await viewModel.disconnectTrustedPeer(peerId: dev.id) }
                            }
                        }
                    ).flxPad(2, 4)
                )
            }
        }
        return flxVL(7, rows).flxPad(11, 10).craftElevatedCard(palette: p, cornerRadius: 10)
    }
}

@MainActor @inline(never)
private func MenuBarNodeRow(
    node: OutboundNode,
    isSelected: Bool,
    latencyDisplay: NodeLatencyDisplay,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onSelect: @escaping () -> Void
) -> AnyView {
    let label = NodeDisplayFormatter.humanizedNodeLabel(for: node, localeStore: localeStore)
    let latStr = latencyText(for: latencyDisplay, localeStore: localeStore)
    let latCol = craftLatencyColor(for: latencyDisplay, palette: palette)
    return _flxHoverState { isHovered in
        _flxPlainBtn(
            flxH5(6, SignalStrengthBars(display: latencyDisplay, palette: palette, compact: true).flxFrame(width: 12), flxText(label, 12, isSelected ? .semibold : .regular, palette.textPrimary).flxLineLimit(1), flxSpacer(4), flxNumericText(latStr, 11, .regular, latCol).ltrTechnicalField(), palette.ic("checkmark", _fs(19, 2, 25)).flxOpacity(isSelected ? 1.0 : 0.0).flxFrame(width: 12))
            .flxPadH(7).flxFrame(height: 28)
            .craftBg(isSelected ? palette.rowSelectedFill : (isHovered ? palette.rowHoverFill : .clear), radius: 7)
            .flxShapeRR(7),
            action: onSelect
        )
    }
}
