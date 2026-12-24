// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Page 0 (`首页`): V1 aligned Home screen matching `flx-design.html`:
/// - Top bar: `首页` title <-> `[总览 | 拓扑]` segmented toggle
/// - Proxy section: `代理` + `全部测速` / `节点与规则 ›` + `HomeHeroControlCard`
/// - Mesh section right below: `组网` + online summary + `+ 配对设备` / `管理组网 ›` + device rows
///   separated by `0.5pt` hairlines with clickable IP copy and per-device toggle switch
/// - V1 scope cleanly hides AI governance banners and Live Connections
@MainActor @inline(never)
func HomeOverviewView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let isTopo = viewModel.v1State.homeDisplayMode == .topology
    let viewToggle = flxSegmented(
        labels: ["总览", "拓扑"],
        selected: isTopo ? 1 : 0,
        palette: p,
        compact: true
    ) { idx in
        viewModel.v1State.homeDisplayMode = (idx == 1) ? .topology : .overview
        viewModel.v1State.notifyChange()
    }
    let pageHeader = flxH3(10,
        p.u(localeStore, _Uk.nav_home, _fs(34, 2, 21)).flxTrack(-0.3),
        flxSpacer(8),
        viewToggle
    )

    if isTopo {
        return flxV2(0,
            pageHeader.flxPad(.top, 36).flxPadH(24).flxPad(.bottom, 10),
            HomeTopologyView(viewModel: viewModel, palette: p, localeStore: localeStore)
        ).flxFill().flxFillBg(p.stage)
    }

    let alertStrip: AnyView? = viewModel.status?.pendingTx != nil
        ? flxH5(8, p.dot(29), p.u(localeStore, _Uk.tx_banner, _fs(25, 1, 21)), flxSpacer(), p.ubt(localeStore, _Uk.tx_cancel) { await viewModel.rollbackPendingTransaction() }, p.upbt(localeStore, _Uk.tx_confirm, nil, _bf(28, 12, 24, false, false)) { await viewModel.confirmPendingTransaction() }).flxPadH(14).flxFrame(height: 38).craftElevatedCard(palette: p, cornerRadius: 10)
        : nil

    // Proxy section
    let hasNodes = !viewModel.routableUserNodes.isEmpty
    let proxyHeader = flxH4(8,
        p.t("代理", _fs(24, 2, 22)),
        flxSpacer(8),
        hasNodes ? _flxPlainTask(p.t(viewModel.isTestingLatency ? "测速中…" : "全部测速", _fs(22, 0, 23)).flxPadH(6).flxFrame(height: 22)) {
            await viewModel.testLatency()
        }.flxDisabled(viewModel.isTestingLatency) : AnyView(EmptyView()),
        _flxPlainBtn(p.t("节点与规则 ›", _fs(22, 0, 23)).flxPadH(6).flxFrame(height: 22)) {
            viewModel.openProxySubTab(.subs)
        }
    ).flxPadH(2)

    let proxyCard: AnyView = hasNodes
        ? HomeHeroControlCard(viewModel: viewModel, palette: p, localeStore: localeStore)
        : flxH3(12,
            flxV2(2,
                p.t("尚未添加订阅或节点", _fs(26, 1, 21)),
                p.t("当前互联网走系统原生直连", _fs(23, 0, 23))
            ),
            flxSpacer(8),
            p.b("+ 添加订阅或节点", nil, _bf(26, 10, 22, false, false)) {
                viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
            }
        ).flxPad(16, 13).craftElevatedCard(palette: p, cornerRadius: 10)

    // Mesh section right below Proxy
    let peers = viewModel.activeCircleMeshDevices
    let onlineCount = peers.filter { $0.isConnected }.count + 1
    let totalCount = peers.count + 1
    let circleCount = max(1, viewModel.wave3031.circles.count)
    let meshHeader = flxH4(8,
        flxH2(8,
            p.t("组网", _fs(24, 2, 22)),
            p.n("\(circleCount) 个局域网 · \(onlineCount)/\(totalCount) 台设备在线", _fs(22, 0, 23))
        ),
        flxSpacer(8),
        _flxPlainBtn(p.t("+ 配对设备", _fs(22, 0, 23)).flxPadH(6).flxFrame(height: 22)) {
            viewModel.openQuickPairSheet(joinMode: false)
        },
        _flxPlainBtn(p.t("管理组网 ›", _fs(22, 0, 23)).flxPadH(6).flxFrame(height: 22)) {
            viewModel.selectPage(.devices)
        }
    ).flxPadH(2)

    let meshCard: AnyView
    if peers.isEmpty {
        meshCard = flxH3(12,
            flxV2(2,
                p.t("尚未配对其他设备", _fs(26, 1, 21)),
                p.t("把手机、家里电脑连进同一私密虚拟局域网，随时直连互通", _fs(23, 0, 23, 1))
            ),
            flxSpacer(8),
            p.b("+ 配对设备", nil, _bf(26, 10, 22, false, false)) {
                viewModel.openQuickPairSheet(joinMode: false)
            }
        ).flxPad(16, 13).craftElevatedCard(palette: p, cornerRadius: 10)
    } else {
        var devRows: [AnyView] = [
            _homeMeshRow(
                icon: "laptopcomputer",
                name: viewModel.v1State.selfDeviceName,
                badge: "本机",
                ip: viewModel.v1State.selfVirtualIp,
                isOnline: true,
                isEnabled: !viewModel.v1State.selfShieldsUp,
                palette: p,
                onCopyIp: {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(viewModel.v1State.selfVirtualIp, forType: .string)
                    viewModel.showToast("已复制 IP：\(viewModel.v1State.selfVirtualIp)", tone: .info, logToRuntime: false)
                },
                onToggle: { next in
                    viewModel.v1State.selfShieldsUp = !next
                    viewModel.v1State.notifyChange()
                }
            )
        ]
        for dev in peers {
            devRows.append(p.div())
            let ipStr = dev.virtualIp.isEmpty ? "100.64.1.2" : dev.virtualIp
            devRows.append(_homeMeshRow(
                icon: DevicesDisplayHelper.symbol(for: dev.name),
                name: dev.name,
                badge: nil,
                ip: ipStr,
                isOnline: dev.isConnected,
                isEnabled: dev.isConnected,
                palette: p,
                onCopyIp: {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(ipStr, forType: .string)
                    viewModel.showToast("已复制 IP：\(ipStr)", tone: .info, logToRuntime: false)
                },
                onToggle: { next in
                    flxTask {
                        if next { _ = await viewModel.reconnectTrustedPeer(peerId: dev.id) }
                        else { _ = await viewModel.disconnectTrustedPeer(peerId: dev.id) }
                    }
                }
            ))
        }
        meshCard = flxVL(0, devRows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
    }

    var sections: [AnyView] = [pageHeader]
    if let alertStrip { sections.append(alertStrip) }
    if viewModel.releaseScope.showsBuiltinAi && viewModel.totalActiveAiGovernanceCount > 0 {
        let aiCount = viewModel.totalActiveAiGovernanceCount
        sections.append(_flxPlainBtn(
            flxH5(8, p.ic("sparkles", _fs(24, 1, 22)), p.dot(29, 5.5), p.n(localeStore.ui(_Uk.home_pill_ai_active, "count", "\(aiCount)"), _fs(24, 1, 21)), flxSpacer(), p.ic("chevron.right", _fs(19, 2, 23)))
            .flxPadH(16).flxFrame(height: 38).craftElevatedCard(palette: p, cornerRadius: 10)
        ) { viewModel.openSettings(section: .aiModels) })
    }
    sections.append(flxV2(8, proxyHeader, proxyCard))
    sections.append(flxV2(8, meshHeader, meshCard))

    return flxScroll(.vertical, indicators: false,
        flxVL(16, sections)
            .flxFlexFrame(maxWidth: 720, alignment: .leading)
            .flxPad(.top, 36).flxPadH(24).flxPad(.bottom, 24)
            .flxFlexFrame(maxWidth: .infinity, alignment: .center)
    )
    .flxClip().flxFill().flxFillBg(p.stage)
    .flxOnAppear {
        guard viewModel.connectionPhase == .connected else { return }
        if viewModel.userRules.isEmpty && viewModel.servicePacks.isEmpty { flxTask { await viewModel.refreshRules() } }
        if viewModel.meshPeers.isEmpty && viewModel.liquidStatus == nil { flxTask { await viewModel.fetchDevicesCollections() } }
        flxTask { await viewModel.fetchActiveExits() }
    }
}

@MainActor @inline(never)
private func _homeMeshRow(
    icon: String,
    name: String,
    badge: String?,
    ip: String,
    isOnline: Bool,
    isEnabled: Bool,
    palette p: FlxCraftPalette,
    onCopyIp: @escaping () -> Void,
    onToggle: @escaping (Bool) -> Void
) -> AnyView {
    var leftItems: [AnyView] = [
        p.ic(icon, _fs(25, 0, isOnline ? 21 : 23)).flxFrame(width: 24, height: 24).flxBox(p, 4, 5, 6),
        p.t(name, _fs(25, 1, isOnline ? 21 : 22, 1))
    ]
    if let badge {
        leftItems.append(p.t(badge, _fs(20, 0, 22)).flxPadH(6).flxFrame(height: 18).flxBg(p, 10, 5))
    }
    leftItems.append(CraftStatusDot(color: isOnline ? p.statusGreen : p.textTertiary, size: 5.5))
    let ipBtn = _flxPlainBtn(
        flxH2(4, p.n(ip, _fs(22, 0, 23, 5)), p.ic("doc.on.doc", _fs(18, 0, 23)))
            .flxPadH(6).flxFrame(height: 22).flxShapeRR(5),
        action: onCopyIp
    ).flxHelp("点击复制虚拟 IP")
    return flxH4(8,
        flxHL(7, leftItems),
        flxSpacer(8),
        ipBtn,
        CraftToggleSwitch(isOn: isEnabled, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: name, onToggle: onToggle)
    ).flxPad(14, 10)
}
