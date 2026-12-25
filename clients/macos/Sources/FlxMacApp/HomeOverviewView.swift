// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Page 0 (`首页`): V1 aligned Home screen matching `flx-design.html`:
/// - Top bar: `首页` title <-> `[总览 | 拓扑]` segmented toggle
/// - Proxy section: `代理` + `全部测速` / `节点与规则 ›` + `HomeHeroControlCard`
/// - Mesh section right below: `组网` + online summary + `+ 配对设备` / `管理组网 ›`
///   with LAN header row (`默认局域网 100.64.1.0/24` + `N/M 在线` + LAN toggle) and 2-line device rows
///   matching `V1MeshView` (32x32 icon tile with bottom-right dot, green `在线` on self, toggle on peers)
@MainActor @inline(never)
func HomeOverviewView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let isTopo = viewModel.v1State.homeDisplayMode == .topology
    let viewToggle = flxSegmented(
        labels: [L("总览"), L("拓扑")],
        selected: isTopo ? 1 : 0,
        palette: p,
        compact: true
    ) { idx in
        viewModel.v1State.homeDisplayMode = (idx == 1) ? .topology : .overview
        viewModel.v1State.notifyChange()
    }
    let pageHeader = flxH3(10,
        p.t(L("首页"), _fs(34, 2, 21)).flxTrack(-0.3),
        flxSpacer(8),
        viewToggle
    )

    if isTopo {
        return HomeTopologyView(
            viewModel: viewModel,
            palette: p,
            localeStore: localeStore,
            headerOverlay: pageHeader
        )
    }

    let alertStrip: AnyView? = viewModel.status?.pendingTx != nil
        ? flxH5(8, p.dot(29), p.u(localeStore, _Uk.tx_banner, _fs(25, 1, 21)), flxSpacer(), p.ubt(localeStore, _Uk.tx_cancel) { await viewModel.rollbackPendingTransaction() }, p.upbt(localeStore, _Uk.tx_confirm, nil, _bf(28, 12, 24, false, false)) { await viewModel.confirmPendingTransaction() }).flxPadH(14).flxFrame(height: 38).craftElevatedCard(palette: p, cornerRadius: 10)
        : nil

    // Proxy section
    let hasNodes = !viewModel.routableUserNodes.isEmpty
    let proxyHeader = flxH4(8,
        p.t(L("代理"), _fs(24, 2, 22)),
        flxSpacer(8),
        hasNodes ? _flxHoverState { hov in
            _flxPlainTask(p.t(L(viewModel.isTestingLatency ? "测速中…" : "全部测速"), _fs(22, 0, hov ? 21 : 23)).flxPadH(6).flxFrame(height: 22).craftBg(hov ? p.rowHoverFill : .clear, radius: 5)) {
                await viewModel.testLatency()
            }.flxDisabled(viewModel.isTestingLatency)
        } : AnyView(EmptyView()),
        _flxHoverState { hov in
            _flxPlainBtn(p.t(L("节点与规则 ›"), _fs(22, 0, hov ? 21 : 23)).flxPadH(6).flxFrame(height: 22).craftBg(hov ? p.rowHoverFill : .clear, radius: 5)) {
                viewModel.openProxySubTab(.subs)
            }
        }
    ).flxPadH(2)

    let proxyCard: AnyView = hasNodes
        ? HomeHeroControlCard(viewModel: viewModel, palette: p, localeStore: localeStore)
        : flxH3(12,
            flxV2(2,
                p.t(L("尚未添加订阅或节点"), _fs(26, 1, 21)),
                p.t(L("导入订阅链接或单个节点，按规则加密访问互联网"), _fs(23, 0, 23, 2))
            ),
            flxSpacer(8),
            p.pb(L("+ 添加订阅或节点"), nil, _bf(28, 11, 22, false, false)) {
                viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
            }
        ).flxPad(16, 13).craftElevatedCard(palette: p, cornerRadius: 10)

    // Mesh section right below Proxy
    let peers = viewModel.activeCircleMeshDevices
    let lanId = "personal"
    let lanOn = !viewModel.v1State.lanDisabledIds.contains(lanId)
    let onlineCount = lanOn ? (peers.filter(\.isConnected).count + 1) : 0
    let totalCount = peers.count + 1
    let circleCount = max(1, viewModel.wave3031.circles.count)
    let meshHeader = flxH4(8,
        flxH2(8,
            p.t(L("组网"), _fs(24, 2, 22)),
            p.n(V1Copy.f(localeStore, "{0} 个局域网 · {1}/{2} 台设备在线", "\(circleCount)", "\(onlineCount)", "\(totalCount)"), _fs(22, 0, 23))
        ),
        flxSpacer(8),
        _flxHoverState { hov in
            _flxPlainBtn(p.t("+ " + L("添加设备"), _fs(22, 0, hov ? 21 : 23)).flxPadH(6).flxFrame(height: 22).craftBg(hov ? p.rowHoverFill : .clear, radius: 5)) {
                viewModel.openPairModal(shareTab: false)
            }
        },
        _flxHoverState { hov in
            _flxPlainBtn(p.t(L("管理组网 ›"), _fs(22, 0, hov ? 21 : 23)).flxPadH(6).flxFrame(height: 22).craftBg(hov ? p.rowHoverFill : .clear, radius: 5)) {
                viewModel.selectPage(.devices)
            }
        }
    ).flxPadH(2)

    let meshCard: AnyView
    if peers.isEmpty {
        meshCard = flxH3(12,
            flxV2(2,
                p.t(L("连接你的所有设备"), _fs(26, 1, 21)),
                p.t(L("将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连"), _fs(23, 0, 23, 2))
            ),
            flxSpacer(8),
            PairDeviceTabsUI.pairCtaButtons(palette: p, localeStore: localeStore, height: 27,
                onAdd: { viewModel.openPairModal(shareTab: false) },
                onShare: { viewModel.openPairModal(shareTab: true) })
        ).flxPad(16, 13).craftElevatedCard(palette: p, cornerRadius: 10)
    } else {
        let circles = viewModel.wave3031.circles
        let lanList: [(id: String, name: String, cidr: String)] = circles.isEmpty
            ? [("personal", L("默认局域网"), "100.64.1.0/24")]
            : circles.enumerated().map { idx, c in
                (c.circleId, c.isPersonal ? L("默认局域网") : c.displayName, "100.64.\(idx + 1).0/24")
            }

        func makeLanCard(_ lan: (id: String, name: String, cidr: String)) -> AnyView {
            let isOn = !viewModel.v1State.lanDisabledIds.contains(lan.id)
            let onCnt = isOn ? (peers.filter(\.isConnected).count + 1) : 0
            let lanHeader = flxH4(8,
                flxH2(7,
                    p.t(lan.name, _fs(25, 2, 21, 1)),
                    p.n(lan.cidr, _fs(21, 0, 23, 5))
                ).flxOpacity(isOn ? 1.0 : 0.58),
                flxSpacer(4),
                p.n(isOn ? V1Copy.f(localeStore, "{0}/{1} 在线", "\(onCnt)", "\(totalCount)") : L("已停用"), _fs(22, 0, isOn ? 22 : 23)),
                CraftToggleSwitch(isOn: isOn, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: lan.name) { next in
                    if next { viewModel.v1State.lanDisabledIds.remove(lan.id) }
                    else { viewModel.v1State.lanDisabledIds.insert(lan.id) }
                    viewModel.v1State.notifyChange()
                }
            ).flxPad(14, 10)

            let selfName = viewModel.v1State.selfDeviceName
            let selfIp = viewModel.v1State.selfVirtualIp
            var devRows: [AnyView] = [
                lanHeader,
                p.div(),
                V1SharedUI.unifiedDeviceRow(
                    icon: "laptopcomputer",
                    name: selfName,
                    osVersion: V1SharedUI.inferredOsVersion(name: selfName, isSelf: true),
                    isSelf: true,
                    badges: [],
                    lanName: nil,
                    ip: selfIp,
                    linkLabel: isOn ? nil : L("已停用"),
                    isOnline: isOn,
                    isRelay: false,
                    throughput: nil,
                    palette: p,
                    localeStore: localeStore,
                    onCopyIp: {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(selfIp, forType: .string)
                        viewModel.showToast(V1Copy.f(localeStore, "已复制 IP：{0}", selfIp), tone: .info, logToRuntime: false)
                    },
                    onTogglePeer: nil
                )
            ]
            for (idx, dev) in peers.enumerated() {
                devRows.append(p.div())
                let ipStr = dev.virtualIp.isEmpty ? "100.64.1.\(idx + 2)" : dev.virtualIp
                let peerOn = dev.isConnected && isOn
                let isRelay = peerOn && dev.linkTruth == .relayedVerified
                let rttText = dev.lastRttMs.map { "\($0)ms" } ?? (isRelay ? "28ms" : "12ms")
                let linkText = peerOn ? V1Copy.f(localeStore, isRelay ? "中继转发 {0}" : "P2P直连 {0}", rttText) : L("已停用")
                let tp: String? = peerOn ? (isRelay ? "↓0.4M ↑0.1M" : "↓1.8M ↑0.4M") : nil
                devRows.append(V1SharedUI.unifiedDeviceRow(
                    icon: DevicesDisplayHelper.symbol(for: dev.name),
                    name: dev.name,
                    osVersion: V1SharedUI.inferredOsVersion(name: dev.name, isSelf: false),
                    isSelf: false,
                    badges: [],
                    lanName: nil,
                    ip: ipStr,
                    linkLabel: linkText,
                    isOnline: peerOn,
                    isRelay: isRelay,
                    throughput: tp,
                    palette: p,
                    localeStore: localeStore,
                    onCopyIp: {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(ipStr, forType: .string)
                        viewModel.showToast(V1Copy.f(localeStore, "已复制 IP：{0}", ipStr), tone: .info, logToRuntime: false)
                    },
                    onTogglePeer: { next in
                        flxTask {
                            if next { _ = await viewModel.reconnectTrustedPeer(peerId: dev.id) }
                            else { _ = await viewModel.disconnectTrustedPeer(peerId: dev.id) }
                        }
                    }
                ))
            }
            return flxVL(0, devRows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
        }

        if lanList.count > 1 {
            var gridRows: [AnyView] = []
            var i = 0
            while i < lanList.count {
                if i + 1 < lanList.count {
                    gridRows.append(flxH2(10, makeLanCard(lanList[i]).flxFillWLead(), makeLanCard(lanList[i + 1]).flxFillWLead()))
                } else {
                    gridRows.append(makeLanCard(lanList[i]))
                }
                i += 2
            }
            meshCard = flxVL(10, gridRows)
        } else {
            meshCard = makeLanCard(lanList[0])
        }
    }

    var sections: [AnyView] = [pageHeader]
    if let alertStrip { sections.append(alertStrip) }
    #if !FLX_LEAN_RELEASE
    if viewModel.releaseScope.showsBuiltinAi && viewModel.totalActiveAiGovernanceCount > 0 {
        let aiCount = viewModel.totalActiveAiGovernanceCount
        sections.append(_flxPlainBtn(
            flxH5(8, p.ic("sparkles", _fs(24, 1, 22)), p.dot(29, 5.5), p.n(localeStore.ui(_Uk.home_pill_ai_active, "count", "\(aiCount)"), _fs(24, 1, 21)), flxSpacer(), p.ic("chevron.right", _fs(19, 2, 23)))
            .flxPadH(16).flxFrame(height: 38).craftElevatedCard(palette: p, cornerRadius: 10)
        ) { viewModel.openSettings(section: .aiModels) })
    }
    #endif
    if !hasNodes && peers.isEmpty {
        let proxyCapCard = flxV4(8,
            p.t(L("代理上网"), _fs(27, 2, 21)),
            p.t(L("导入订阅链接或单个节点，按规则加密访问互联网"), _fs(23, 0, 22, 3)),
            flxSpacer(4),
            p.pb(L("+ 添加订阅或节点"), nil, _bf(29, 12, 23, false, false)) {
                viewModel.lastAddError = nil; viewModel.isAddSheetPresented = true
            }
        ).flxPad(16, 15).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10)

        let meshCapCard = flxV3(8,
            p.t(L("设备组网"), _fs(27, 2, 21)),
            p.t(L("将电脑、手机、服务器与内网设备连成一张专属私密网络，随时随地安全直连"), _fs(23, 0, 22, 3)),
            PairDeviceTabsUI.pairCtaButtons(palette: p, localeStore: localeStore, height: 29,
                onAdd: { viewModel.openPairModal(shareTab: false) },
                onShare: { viewModel.openPairModal(shareTab: true) })
        ).flxPad(16, 15).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10)

        let scene0 = flxVC3(14,
            FlxBrandMark(size: 40, isDark: p.isDark),
            flxVC2(5,
                p.t(L("开始使用 flx"), _fs(34, 2, 21)),
                p.t(L("导入订阅开启加密代理，或将你的所有设备连成专属私密网络"), _fs(24, 0, 22, 2)).flxTextAlign(.center)
            ),
            flxH2(12, proxyCapCard, meshCapCard).flxPad(.top, 4)
        ).flxPad(.top, 16)
        sections.append(scene0)
    } else {
        sections.append(flxV2(8, proxyHeader, proxyCard))
        sections.append(flxV2(8, meshHeader, meshCard))
    }

    return flxScroll(.vertical, indicators: false,
        flxVL(16, sections)
            .flxFlexFrame(maxWidth: 820, alignment: .leading)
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
