// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Unified 4-dimension Exit Selector (`节点 / 订阅 / 地区 / 协议` + search + custom groups + strategy)
/// shared by `HomeHeroControlCard` popover (`MAC-03`) and `MenuBarPopoverView` expanded picker (`MAC-05`).
@MainActor @inline(never)
func v1UnifiedExitPickerContent(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    showStrategy: Bool = false,
    onPicked: @escaping () -> Void
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let allNodes = viewModel.routableUserNodes
    let subs = viewModel.subscriptions
    let customGroups = viewModel.wave3031.outboundGroups
    let selectedOb = viewModel.status?.selectedOutbound ?? "auto:fastest"
    let isSingle = !selectedOb.hasPrefix("auto:") && allNodes.contains(where: { $0.name == selectedOb })
    let curScope = viewModel.v1State.exitScopeKey

    var regions: [String: (flag: String, count: Int)] = [:]
    var protos: [String: Int] = [:]
    for n in allNodes {
        let rInfo = v1RegionFlag(forNodeName: viewModel.humanizedNodeLabel(n), server: n.server)
        let rk = rInfo?.iso ?? L("其他")
        let prev = regions[rk] ?? (rInfo?.flag ?? "", 0)
        regions[rk] = (prev.flag, prev.count + 1)
        let pk = v1FormatProtocolTag(n.protocolName)
        protos[pk.isEmpty ? L("其他") : pk, default: 0] += 1
    }
    let sortedRegions = regions.keys.sorted { (regions[$0]?.count ?? 0) > (regions[$1]?.count ?? 0) }
    let sortedProtos = protos.keys.sorted { (protos[$0] ?? 0) > (protos[$1] ?? 0) }

    return _flxBagState(_FlxBag(i: 0, s0: "")) { bag in
        let dim = bag.wrappedValue.i // 0=节点, 1=订阅, 2=地区, 3=协议
        let q = _flxTrimLow(bag.wrappedValue.s0)
        let searchBind = Binding<String>(get: { bag.wrappedValue.s0 }, set: { bag.wrappedValue.s0 = $0 })
        let dimTitles = [L("节点"), L("订阅"), L("地区"), L("协议")]

        let dimBar = flxHList(spacing: 2, (0..<4).map { idx in
            let sel = dim == idx
            return _flxPlainBtn(
                p.t(dimTitles[idx], _fs(20, sel ? 2 : 0, sel ? 21 : 22))
                    .flxFlexFrame(maxWidth: .infinity).flxFrame(height: 22)
                    .craftBg(sel ? p.thumbFill : .clear, radius: 4)
            ) { bag.wrappedValue.i = idx }
        }).flxPad(2).craftBoxSurface(fill: p.trackFill, border: p.trackBorder, radius: 6, lineWidth: 0.5)

        let allRow = _flxPlainBtn(
            flxH3(8,
                p.t(V1Copy.f(localeStore, "全部节点（{0}）", "\(allNodes.count)"), _fs(23, (!isSingle && curScope == "all") ? 2 : 1, 21, 1)),
                flxSpacer(4),
                (!isSingle && curScope == "all") ? p.ic("checkmark", _fs(19, 2, 21)) : AnyView(EmptyView())
            ).flxPad(8, 5).craftBg((!isSingle && curScope == "all") ? p.rowSelectedFill : .clear, radius: 6)
        ) {
            viewModel.v1State.exitScopeKey = "all"; viewModel.v1State.notifyChange()
            let strat = viewModel.v1State.exitStrategy
            flxTask { await viewModel.selectNode("auto:\(strat)") }
            onPicked()
        }

        var rows: [AnyView] = [allRow, dimBar]
        if dim == 0 {
            rows.append(
                flxTextField(L("搜索节点..."), text: searchBind, size: 11.5, color: p.textPrimary)
                    .flxPad(8, 5).flxBox(p, 9, 5, 6)
            )
        }

        var listItems: [AnyView] = []
        if !customGroups.isEmpty && q.isEmpty && dim == 0 {
            listItems.append(p.t(L("我的分组"), _fs(20, 2, 23)).flxPad(8, 3))
            for grp in customGroups {
                let gKey = "grp:\(grp.groupId)"
                let sel = !isSingle && curScope == gKey
                listItems.append(_flxPlainBtn(
                    flxH3(6, p.t(grp.name, _fs(23, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(grp.nodeIds.count)", _fs(21, 0, 23)))
                        .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                ) {
                    viewModel.v1State.exitScopeKey = gKey; viewModel.v1State.notifyChange()
                    if let first = grp.nodeIds.first { flxTask { await viewModel.selectNode(first) } }
                    onPicked()
                })
            }
        }

        if dim == 0 {
            let filtered = q.isEmpty ? allNodes : allNodes.filter {
                viewModel.humanizedNodeLabel($0).lowercased().contains(q) || $0.name.lowercased().contains(q)
            }
            for node in filtered.prefix(24) {
                let sel = isSingle && selectedOb == node.name
                let lat = latencyText(for: viewModel.latencyDisplay(for: node), localeStore: localeStore)
                listItems.append(_flxPlainBtn(
                    flxH4(6,
                        SignalStrengthBars(display: viewModel.latencyDisplay(for: node), palette: p, compact: true).flxFrame(width: 12),
                        p.t(viewModel.humanizedNodeLabel(node), _fs(23, sel ? 2 : 0, 21, 1)).flxFillWLead(),
                        flxSpacer(4),
                        p.n(lat, _fs(20, 0, 23, 4))
                    ).flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                ) {
                    viewModel.v1State.exitScopeKey = node.name; viewModel.v1State.notifyChange()
                    flxTask { await viewModel.selectNode(node.name) }
                    onPicked()
                })
            }
        } else if dim == 1 {
            for sub in subs {
                let sel = !isSingle && curScope == sub.group
                let cnt = allNodes.filter { $0.group == sub.group }.count
                listItems.append(_flxPlainBtn(
                    flxH3(6, p.t(sub.group, _fs(23, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(cnt)", _fs(21, 0, 23)))
                        .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                ) {
                    viewModel.v1State.exitScopeKey = sub.group; viewModel.v1State.notifyChange()
                    flxTask { await viewModel.selectNode("auto:\(viewModel.v1State.exitStrategy)") }
                    onPicked()
                })
            }
        } else if dim == 2 {
            for iso in sortedRegions {
                let rKey = "region:\(iso)"
                let sel = !isSingle && curScope == rKey
                let info = regions[iso]
                let lbl = (info?.flag.isEmpty ?? true) ? iso : "\(info?.flag ?? "") \(iso)"
                listItems.append(_flxPlainBtn(
                    flxH3(6, p.t(lbl, _fs(23, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(info?.count ?? 0)", _fs(21, 0, 23)))
                        .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                ) {
                    viewModel.v1State.exitScopeKey = rKey; viewModel.v1State.notifyChange()
                    flxTask { await viewModel.selectNode("auto:\(iso)") }
                    onPicked()
                })
            }
        } else {
            for pk in sortedProtos {
                let pKey = "proto:\(pk)"
                let sel = !isSingle && curScope == pKey
                listItems.append(_flxPlainBtn(
                    flxH3(6, p.m(pk, _fs(22, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(protos[pk] ?? 0)", _fs(21, 0, 23)))
                        .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                ) {
                    viewModel.v1State.exitScopeKey = pKey; viewModel.v1State.notifyChange()
                    flxTask { await viewModel.selectNode("auto:\(viewModel.v1State.exitStrategy)") }
                    onPicked()
                })
            }
        }

        if listItems.isEmpty {
            listItems.append(p.t(L("没有匹配的节点"), _fs(22, 0, 23)).flxPad(8, 8))
        }
        rows.append(flxScroll(.vertical, indicators: false, flxVL(1, listItems)).flxFlexFrame(maxHeight: 186))

        if showStrategy {
            let strats = [("fastest", L("速度优先")), ("failover", L("故障转移")), ("random", L("随机均衡"))]
            let stratIdx = strats.firstIndex(where: { $0.0 == viewModel.v1State.exitStrategy }) ?? 0
            rows.append(p.div())
            rows.append(flxSegmented(labels: strats.map(\.1), selected: stratIdx, palette: p, compact: true, equalWidth: true) { idx in
                viewModel.v1State.exitStrategy = strats[idx].0; viewModel.v1State.notifyChange()
                flxTask { await viewModel.selectNode("auto:\(strats[idx].0)") }
            })
        }

        return flxVL(5, rows)
    }
}
