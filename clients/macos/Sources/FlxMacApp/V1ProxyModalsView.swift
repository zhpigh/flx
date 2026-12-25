// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 Add/Edit Node modal with collapsible `高级协议参数与链式跳板` (`dialer_proxy`).
@MainActor @inline(never)
func V1NodeEditModalView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let protos = ["VLESS", "Hysteria2", "TUIC", "Trojan", "Shadowsocks", "VMess", "WireGuard", "AnyTLS", "SOCKS5"]
    return _flxIntState(0) { st in
        let advOpen = (st.wrappedValue & 1) != 0
        let draft = viewModel.v1State.nodeEditDraft
        let nameBind = Binding<String>(get: { viewModel.v1State.nodeEditDraft.name }, set: { viewModel.v1State.nodeEditDraft.name = $0; viewModel.v1State.notifyChange() })
        let serverBind = Binding<String>(get: { viewModel.v1State.nodeEditDraft.server }, set: { viewModel.v1State.nodeEditDraft.server = $0; viewModel.v1State.notifyChange() })
        let portBind = Binding<String>(get: { viewModel.v1State.nodeEditDraft.port }, set: { viewModel.v1State.nodeEditDraft.port = $0.filter(\.isNumber); viewModel.v1State.notifyChange() })
        let credBind = Binding<String>(get: { viewModel.v1State.nodeEditDraft.credential }, set: { viewModel.v1State.nodeEditDraft.credential = $0; viewModel.v1State.notifyChange() })
        let transBind = Binding<String>(get: { viewModel.v1State.nodeEditDraft.transport }, set: { viewModel.v1State.nodeEditDraft.transport = $0; viewModel.v1State.notifyChange() })
        let sniBind = Binding<String>(get: { viewModel.v1State.nodeEditDraft.sni }, set: { viewModel.v1State.nodeEditDraft.sni = $0; viewModel.v1State.notifyChange() })

        let protoMenu = flxMenu(protos.map { pr in
            .item(pr, icon: draft.protocolName.caseInsensitiveCompare(pr) == .orderedSame ? "checkmark" : nil) {
                viewModel.v1State.nodeEditDraft.protocolName = pr; viewModel.v1State.notifyChange()
            }
        }, label: flxH2(4, p.t(draft.protocolName, _fs(24, 1, 21, 1)), p.ic("chevron.down", _fs(18, 2, 23)))
            .flxPadH(9).flxFrame(width: 110, height: 30).flxBox(p, 9, 5, 7), fixed: true)

        let noneDirect = V1Copy.t(localeStore, "无（直连）")
        let otherNodes = viewModel.routableUserNodes.filter { $0.name != draft.originalName }
        var dialerItems: [FlxMenuItem] = [
            .item(noneDirect, icon: draft.dialerProxy.isEmpty ? "checkmark" : nil) {
                viewModel.v1State.nodeEditDraft.dialerProxy = ""; viewModel.v1State.notifyChange()
            }
        ]
        for node in otherNodes {
            dialerItems.append(.item(viewModel.humanizedNodeLabel(node), icon: draft.dialerProxy == node.name ? "checkmark" : nil) {
                viewModel.v1State.nodeEditDraft.dialerProxy = node.name; viewModel.v1State.notifyChange()
            })
        }
        let dialerLabel = draft.dialerProxy.isEmpty ? noneDirect : viewModel.humanizedNodeLabel(forOutboundName: draft.dialerProxy)
        let dialerMenu = flxMenu(dialerItems, label: flxH2(4, p.t(dialerLabel, _fs(23, 0, 21, 1)), p.ic("chevron.down", _fs(17, 2, 23)))
            .flxPadH(8).flxFrame(height: 26).flxBox(p, 3, 5, 6), fixed: true)

        var rows: [AnyView] = [
            flxSp2(8, p.t(V1Copy.t(localeStore, draft.isEdit ? "编辑节点" : "新增节点"), _fs(30, 2, 21)), _flxPlainBtn(p.ic("xmark", _fs(22, 2, 22)).flxFrame(width: 26, height: 26)) {
                viewModel.v1State.isNodeModalPresented = false; viewModel.v1State.notifyChange()
            }),
            flxV2(5, p.t(V1Copy.t(localeStore, "节点名称"), _fs(22, 1, 22)), flxTextField(V1Copy.t(localeStore, "例如：香港专线 01"), text: nameBind, color: p.textPrimary).flxPad(10, 7).flxBox(p, 9, 5, 7)),
            flxH3(8,
                flxV2(5, p.t(V1Copy.t(localeStore, "协议"), _fs(22, 1, 22)), protoMenu),
                flxV2(5, p.t(V1Copy.t(localeStore, "服务器地址"), _fs(22, 1, 22)), flxTextField("hk-01.edge.flx.dev", text: serverBind, color: p.textPrimary).flxPad(10, 7).flxBox(p, 9, 5, 7).ltrTechnicalField()),
                flxV2(5, p.t(V1Copy.t(localeStore, "端口"), _fs(22, 1, 22)), flxTextField("443", text: portBind, color: p.textPrimary).flxPad(8, 7).flxFrame(width: 68).flxBox(p, 9, 5, 7).ltrTechnicalField())
            ),
            p.div(),
            _flxPlainBtn(flxH2(5, p.ic(advOpen ? "chevron.down" : "chevron.right", _fs(19, 2, 22)), p.t(V1Copy.t(localeStore, "高级协议参数与链式跳板"), _fs(23, 1, 22))).flxFrame(height: 24)) {
                _flxSetBit(st, 1, !advOpen)
            }
        ]
        if advOpen {
            rows.append(
                flxVL(8, [
                    flxV2(4, p.t(V1Copy.t(localeStore, "UUID / 密码 / 凭据"), _fs(21, 1, 22)), flxTextField(V1Copy.t(localeStore, "仅加密保存在本机钥匙串"), text: credBind, size: 11.5, color: p.textPrimary).flxPad(9, 6).flxBox(p, 9, 5, 6).ltrTechnicalField()),
                    flxH2(8,
                        flxV2(4, p.t(V1Copy.t(localeStore, "传输与加密"), _fs(21, 1, 22)), flxTextField("TCP + Reality", text: transBind, size: 11.5, color: p.textPrimary).flxPad(9, 6).flxBox(p, 9, 5, 6).ltrTechnicalField()),
                        flxV2(4, p.t(V1Copy.t(localeStore, "SNI 伪装域名"), _fs(21, 1, 22)), flxTextField("www.apple.com", text: sniBind, size: 11.5, color: p.textPrimary).flxPad(9, 6).flxBox(p, 9, 5, 6).ltrTechnicalField())
                    ),
                    p.div(),
                    flxH3(8,
                        flxV2(2, p.t(V1Copy.t(localeStore, "前置跳板（链式代理）"), _fs(23, 1, 21)), p.t(V1Copy.t(localeStore, "先经另一节点转发再连此节点，用于落地解锁"), _fs(20, 0, 23, 1))),
                        flxSpacer(6),
                        dialerMenu
                    )
                ])
                .flxPad(11).flxBox(p, 4, 5, 8)
            )
        }
        let canSave = !_flxTrim(draft.name).isEmpty && !_flxTrim(draft.server).isEmpty
        rows.append(flxH3(8, flxSpacer(), p.b(V1Copy.t(localeStore, "取消"), nil, _bf(30, 14, 24, false, false)) {
            viewModel.v1State.isNodeModalPresented = false; viewModel.v1State.notifyChange()
        }, p.pbt(V1Copy.t(localeStore, "保存"), nil, _bf(30, 16, 24, false, !canSave)) {
            _ = await viewModel.saveNodeEditModal()
        }))
        return flxVL(12, rows).flxPad(20).flxFrame(width: 472).flxFillBg(p.stage)
            .preferredColorScheme(themeController.preference.preferredColorScheme).flxAny()
    }
}

/// V1 Add/Edit Subscription modal with collapsible `更多拉取选项` (`fetch_via` & `user_agent`).
@MainActor @inline(never)
func V1SubEditModalView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let refOpts = [
        ("24h", V1Copy.t(localeStore, "每 24 小时")),
        ("6h", V1Copy.t(localeStore, "每 6 小时")),
        ("1h", V1Copy.t(localeStore, "每 1 小时")),
        ("off", V1Copy.t(localeStore, "关闭"))
    ]
    let viaAll = SubFetchVia.allCases
    let uaAll = SubUserAgent.allCases

    return _flxIntState(0) { st in
        let advOpen = (st.wrappedValue & 1) != 0
        let draft = viewModel.v1State.subEditDraft
        let nameBind = Binding<String>(get: { viewModel.v1State.subEditDraft.name }, set: { viewModel.v1State.subEditDraft.name = $0; viewModel.v1State.notifyChange() })
        let urlBind = Binding<String>(get: { viewModel.v1State.subEditDraft.url }, set: { viewModel.v1State.subEditDraft.url = $0; viewModel.v1State.notifyChange() })
        let refLabel = refOpts.first(where: { $0.0 == draft.refreshInterval })?.1 ?? V1Copy.t(localeStore, "每 24 小时")
        let refMenu = flxMenu(refOpts.map { opt in
            .item(opt.1, icon: draft.refreshInterval == opt.0 ? "checkmark" : nil) {
                viewModel.v1State.subEditDraft.refreshInterval = opt.0; viewModel.v1State.notifyChange()
            }
        }, label: flxH3(8, p.t(refLabel, _fs(24, 0, 21)), flxSpacer(4), p.ic("chevron.down", _fs(18, 2, 23)))
            .flxPadH(10).flxFrame(height: 30).flxBox(p, 9, 5, 7), fixed: true)

        var rows: [AnyView] = [
            flxSp2(8, p.t(V1Copy.t(localeStore, draft.isEdit ? "编辑订阅" : "新增订阅"), _fs(30, 2, 21)), _flxPlainBtn(p.ic("xmark", _fs(22, 2, 22)).flxFrame(width: 26, height: 26)) {
                viewModel.v1State.isSubModalPresented = false; viewModel.v1State.notifyChange()
            }),
            flxV2(5, p.t(V1Copy.t(localeStore, "订阅名称"), _fs(22, 1, 22)), flxTextField(V1Copy.t(localeStore, "例如：主力线路"), text: nameBind, color: p.textPrimary).flxPad(10, 7).flxBox(p, 9, 5, 7)),
            flxV2(5, p.t(V1Copy.t(localeStore, "订阅链接"), _fs(22, 1, 22)), flxTextField("https://sub.flx.dev/subscribe", text: urlBind, color: p.textPrimary).flxPad(10, 8).flxBox(p, 9, 5, 7).ltrTechnicalField()),
            flxV2(5, p.t(V1Copy.t(localeStore, "自动刷新"), _fs(22, 1, 22)), refMenu),
            p.div(),
            _flxPlainBtn(flxH2(5, p.ic(advOpen ? "chevron.down" : "chevron.right", _fs(19, 2, 22)), p.t(V1Copy.t(localeStore, "更多拉取选项"), _fs(23, 1, 22))).flxFrame(height: 24)) {
                _flxSetBit(st, 1, !advOpen)
            }
        ]
        if advOpen {
            rows.append(
                flxV2(10,
                    flxH3(8,
                        flxV2(2, p.t(V1Copy.t(localeStore, "更新网络路径"), _fs(23, 1, 21)), p.t(V1Copy.t(localeStore, "订阅域名被屏蔽时可切换经代理更新"), _fs(20, 0, 23, 1))),
                        flxSpacer(4),
                        flxSegmented(labels: [V1Copy.t(localeStore, "自动"), V1Copy.t(localeStore, "直连"), V1Copy.t(localeStore, "经代理")], selected: viaAll.firstIndex(of: draft.fetchVia) ?? 0, palette: p, compact: true) { idx in
                            viewModel.v1State.subEditDraft.fetchVia = viaAll[idx]; viewModel.v1State.notifyChange()
                        }
                    ),
                    flxH3(8,
                        flxV2(2, p.t(V1Copy.t(localeStore, "请求标识（UA）"), _fs(23, 1, 21)), p.t(V1Copy.t(localeStore, "兼容校验客户端类型的订阅源"), _fs(20, 0, 23, 1))),
                        flxSpacer(4),
                        flxSegmented(labels: [V1Copy.t(localeStore, "默认"), "Clash", V1Copy.t(localeStore, "小火箭")], selected: uaAll.firstIndex(of: draft.userAgent) ?? 0, palette: p, compact: true) { idx in
                            viewModel.v1State.subEditDraft.userAgent = uaAll[idx]; viewModel.v1State.notifyChange()
                        }
                    )
                )
                .flxPad(11).flxBox(p, 4, 5, 8)
            )
        }
        let canSave = !_flxTrim(draft.url).isEmpty
        rows.append(flxH3(8, flxSpacer(), p.b(V1Copy.t(localeStore, "取消"), nil, _bf(30, 14, 24, false, false)) {
            viewModel.v1State.isSubModalPresented = false; viewModel.v1State.notifyChange()
        }, p.pbt(V1Copy.t(localeStore, "保存"), nil, _bf(30, 16, 24, false, !canSave)) {
            _ = await viewModel.saveSubEditModal()
        }))
        return flxVL(12, rows).flxPad(20).flxFrame(width: 468).flxFillBg(p.stage)
            .preferredColorScheme(themeController.preference.preferredColorScheme).flxAny()
    }
}
