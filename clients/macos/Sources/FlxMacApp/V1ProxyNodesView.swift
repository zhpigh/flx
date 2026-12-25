// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 `代理 → 节点` (`renderUnifiedNodesAndSubs` in `flx-design.html`):
/// - Single-column full-width layout with monochrome `.pop-menu` filter & sort popovers
/// - Supports 4 view dimensions (`按订阅 | 按地区 | 按协议 | 全部节点`), custom outbound groups,
///   O(N) single-pass grouping, and true lazy viewport virtualization via `v1LazyIndexedList`.
@MainActor @inline(never)
func V1ProxyNodesView(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let L: (String) -> String = { V1Copy.t(localeStore, $0) }
    let allNodes = viewModel.routableUserNodes
    let subs = viewModel.subscriptions
    if subs.isEmpty && allNodes.isEmpty {
        return flxVC3(10,
            p.ic("globe", _fs(44, 4, 23)),
            flxVC2(3,
                p.t(L("暂无订阅或节点"), _fs(27, 1, 21)),
                p.t(L("导入订阅链接或添加单个节点后即可启用代理"), _fs(23, 0, 22))
            ),
            p.pb(L("添加订阅或节点"), nil, _bf(30, 14, 24, false, false)) {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            }
        )
        .flxFlexFrame(maxWidth: .infinity)
        .flxPad(24, 52)
        .craftElevatedCard(palette: p, cornerRadius: 10)
    }

    let selectedExitName = viewModel.effectiveDefaultExitNode?.name
    let isProxyOn = viewModel.isProtectedActive
    let subGroupNames = Set(subs.map(\.group))
    var nodesByGroup: [String: [OutboundNode]] = [:]
    var nodesByRegion: [String: (flag: String, nodes: [OutboundNode])] = [:]
    var nodesByProto: [String: [OutboundNode]] = [:]
    nodesByGroup.reserveCapacity(subs.count + 1)
    var manualBucket: [OutboundNode] = []
    for node in allNodes {
        if let grp = node.group, !grp.isEmpty, subGroupNames.contains(grp) {
            nodesByGroup[grp, default: []].append(node)
        } else {
            manualBucket.append(node)
        }
        let regionInfo = v1RegionFlag(forNodeName: viewModel.humanizedNodeLabel(node), server: node.server)
        let rKey = regionInfo?.iso ?? L("其他")
        var rEntry = nodesByRegion[rKey] ?? (flag: regionInfo?.flag ?? "", nodes: [])
        rEntry.nodes.append(node)
        nodesByRegion[rKey] = rEntry
        let pKey = v1FormatProtocolTag(node.protocolName)
        let protoBucket = pKey.isEmpty ? L("其他") : pKey
        nodesByProto[protoBucket, default: []].append(node)
    }
    let sortedRegionKeys = nodesByRegion.keys.sorted { (nodesByRegion[$0]?.nodes.count ?? 0) > (nodesByRegion[$1]?.nodes.count ?? 0) }
    let sortedProtoKeys = nodesByProto.keys.sorted { (nodesByProto[$0]?.count ?? 0) > (nodesByProto[$1]?.count ?? 0) }
    let customGroups = viewModel.wave3031.outboundGroups

    // bag.s0 = active view (`all` | `sub:...` | `region:...` | `proto:...` | `grp:...`), s1 = search, s2 = sort, i = allDim (0=sub,1=region,2=proto,3=node)
    return _flxBagState(_FlxBag(i: 0, s0: "all", s1: "", s2: "default")) { bag in
        let allDim = bag.wrappedValue.i
        let filterKey = bag.wrappedValue.s0
        let searchQuery = bag.wrappedValue.s1
        let sortMode = bag.wrappedValue.s2
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        let dimLabels = [L("订阅"), L("地区"), L("协议"), L("节点")]
        let allDimTitles = [L("全部订阅"), L("全部地区"), L("全部协议"), L("全部节点")]
        let allDimCounts = [subs.count, sortedRegionKeys.count, sortedProtoKeys.count, allNodes.count]

        let filterLabel: String = {
            if filterKey == "all" { return allDimTitles[min(max(allDim, 0), 3)] }
            if filterKey.hasPrefix("sub:") { return String(filterKey.dropFirst(4)) }
            if filterKey.hasPrefix("region:") {
                let iso = String(filterKey.dropFirst(7))
                let fl = nodesByRegion[iso]?.flag ?? ""
                return fl.isEmpty ? iso : "\(fl) \(iso)"
            }
            if filterKey.hasPrefix("proto:") { return String(filterKey.dropFirst(6)) }
            if filterKey.hasPrefix("grp:") {
                let gid = String(filterKey.dropFirst(4))
                return customGroups.first(where: { $0.groupId == gid })?.name ?? allDimTitles[0]
            }
            return allDimTitles[0]
        }()

        let leftFilterPop = _flxHoverState { hovered in
            v1CustomPopButton(palette: p, accessibilityLabel: filterLabel) { isOpen in
                flxH2(5, p.t(filterLabel, _fs(24, 1, 21, 1)), flxActionIcon(.chevDown, size: 11.5, color: (hovered || isOpen) ? p.textPrimary : p.textSecondary))
                    .flxPadH(10).flxFrame(height: 32)
                    .craftBg((hovered || isOpen) ? p.rowHoverFill : .clear, radius: 6)
                    .flxShapeRR(6)
            } content: { dismiss in
                let isAll = filterKey == "all"
                let dimRow = flxHList(spacing: 2, (0..<4).map { dIdx in
                    let sel = allDim == dIdx
                    return _flxPlainBtn(
                        p.t(dimLabels[dIdx], _fs(21, sel ? 2 : 0, sel ? 21 : 22))
                            .flxFlexFrame(maxWidth: .infinity).flxFrame(height: 22)
                            .craftBg(sel ? p.thumbFill : .clear, radius: 4)
                    ) {
                        bag.wrappedValue.i = dIdx
                        bag.wrappedValue.s0 = "all"
                    }
                }).flxPad(2).craftBoxSurface(fill: p.trackFill, border: p.trackBorder, radius: 6, lineWidth: 0.5)

                var popRows: [AnyView] = [
                    _flxPlainBtn(
                        flxH3(8,
                            p.t(allDimTitles[min(max(allDim, 0), 3)], _fs(24, isAll ? 2 : 1, 21)),
                            flxSpacer(4),
                            p.n("\(allDimCounts[min(max(allDim, 0), 3)])", _fs(22, 0, 23))
                        ).flxPad(8, 5).craftBg(isAll ? p.rowSelectedFill : .clear, radius: 6)
                    ) { bag.wrappedValue.s0 = "all"; dismiss() },
                    dimRow.flxPadH(4).flxPad(.bottom, 4)
                ]

                popRows.append(
                    flxH3(6,
                        p.t(L("我的分组"), _fs(21, 2, 23)),
                        flxSpacer(4),
                        _flxPlainBtn(flxActionIcon(.plus, size: 12, color: p.textSecondary).flxFrame(width: 18, height: 18)) {
                            dismiss()
                            viewModel.wave3031.editingGroup = nil
                            viewModel.wave3031.isGroupSheetPresented = true
                        }.flxHelp(L("新增节点组"))
                    ).flxPad(8, 3)
                )
                for grp in customGroups {
                    let key = "grp:\(grp.groupId)"
                    let sel = filterKey == key
                    popRows.append(
                        flxH4(6,
                            _flxPlainBtn(
                                flxH3(8, p.t(grp.name, _fs(24, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(grp.nodeIds.count)", _fs(22, 0, 23)))
                                    .flxFillWLead()
                            ) { bag.wrappedValue.s0 = key; dismiss() },
                            _flxPlainBtn(p.ic("pencil", _fs(19, 0, 23)).flxFrame(width: 20, height: 20)) {
                                dismiss()
                                viewModel.wave3031.editingGroup = grp
                                viewModel.wave3031.isGroupSheetPresented = true
                            }.flxHelp(L("编辑分组")),
                            AnyView(EmptyView()),
                            AnyView(EmptyView())
                        ).flxPad(8, 4).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                    )
                }

                if allDim != 3 {
                    let secTitle = allDim == 0 ? L("按订阅") : (allDim == 1 ? L("按地区") : L("按协议"))
                    popRows.append(p.t(secTitle, _fs(21, 2, 23)).flxPad(8, 4))
                    var listRows: [AnyView] = []
                    if allDim == 0 {
                        for sub in subs {
                            let key = "sub:\(sub.group)"
                            let sel = filterKey == key
                            let cnt = nodesByGroup[sub.group]?.count ?? 0
                            listRows.append(_flxPlainBtn(
                                flxH3(8, p.t(sub.group, _fs(24, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(cnt)", _fs(22, 0, 23)))
                                    .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                            ) { bag.wrappedValue.s0 = key; dismiss() })
                        }
                    } else if allDim == 1 {
                        for iso in sortedRegionKeys {
                            let key = "region:\(iso)"
                            let sel = filterKey == key
                            let entry = nodesByRegion[iso]
                            let fl = entry?.flag ?? ""
                            let lbl = fl.isEmpty ? iso : "\(fl) \(iso)"
                            listRows.append(_flxPlainBtn(
                                flxH3(8, p.t(lbl, _fs(24, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(entry?.nodes.count ?? 0)", _fs(22, 0, 23)))
                                    .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                            ) { bag.wrappedValue.s0 = key; dismiss() })
                        }
                    } else {
                        for proto in sortedProtoKeys {
                            let key = "proto:\(proto)"
                            let sel = filterKey == key
                            listRows.append(_flxPlainBtn(
                                flxH3(8, p.m(proto, _fs(23, sel ? 2 : 0, 21, 1)), flxSpacer(4), p.n("\(nodesByProto[proto]?.count ?? 0)", _fs(22, 0, 23)))
                                    .flxPad(8, 5).craftBg(sel ? p.rowSelectedFill : .clear, radius: 6)
                            ) { bag.wrappedValue.s0 = key; dismiss() })
                        }
                    }
                    popRows.append(flxScroll(.vertical, indicators: false, flxVL(1, listRows)).flxFlexFrame(maxHeight: 180))
                }
                return flxVL(1, popRows).flxFrame(width: 224)
            }
        }

        let sortOptions: [(key: String, name: String, desc: String)] = [
            ("default", L("默认排序"), L("按订阅与添加原始顺序")),
            ("latency", L("延迟优先"), L("延迟从低到高，超时沉底")),
            ("name", L("按名称"), L("按节点名称字母/拼音排序")),
            ("proto", L("按协议"), L("按 VLESS / Hysteria2 等归类"))
        ]
        let sortLabel = sortOptions.first(where: { $0.key == sortMode })?.name ?? L("默认排序")
        var sortEntries: [V1PopEntry] = [.section(L("节点排序方式"))]
        for opt in sortOptions {
            sortEntries.append(.item(
                title: opt.name,
                subtitle: opt.desc,
                selected: sortMode == opt.key,
                showCheck: true
            ) { bag.wrappedValue.s2 = opt.key })
        }

        let searchBind = Binding<String>(get: { bag.wrappedValue.s1 }, set: { bag.wrappedValue.s1 = $0 })
        let bar = V1SharedUI.unifiedBar(
            left: leftFilterPop,
            center: flxTextField(L("搜索订阅或节点..."), text: searchBind, size: 12, color: p.textPrimary).flxPadH(10),
            right: V1SharedUI.unifiedSegPopButton(label: sortLabel, entries: sortEntries, palette: p, minWidth: 214),
            palette: p
        )

        @MainActor func sortedNodes(_ list: [OutboundNode]) -> [OutboundNode] {
            switch sortMode {
            case "latency":
                return list.sorted { lhs, rhs in
                    let lMs = v1NodeLatencyRank(viewModel.latencyDisplay(for: lhs))
                    let rMs = v1NodeLatencyRank(viewModel.latencyDisplay(for: rhs))
                    return lMs != rMs ? lMs < rMs : lhs.name < rhs.name
                }
            case "name":
                return list.sorted { viewModel.humanizedNodeLabel($0) < viewModel.humanizedNodeLabel($1) }
            case "proto":
                return list.sorted {
                    let lp = v1FormatProtocolTag($0.protocolName)
                    let rp = v1FormatProtocolTag($1.protocolName)
                    return lp != rp ? lp < rp : viewModel.humanizedNodeLabel($0) < viewModel.humanizedNodeLabel($1)
                }
            default:
                return list
            }
        }

        @MainActor func nodeMatches(_ node: OutboundNode) -> Bool {
            guard !q.isEmpty else { return true }
            return node.name.lowercased().contains(q)
                || viewModel.humanizedNodeLabel(node).lowercased().contains(q)
                || node.protocolName.lowercased().contains(q)
                || (node.group ?? "").lowercased().contains(q)
        }

        var cards: [AnyView] = []
        if filterKey != "all" || allDim == 3 {
            let scoped: [OutboundNode] = {
                if filterKey.hasPrefix("sub:") { return nodesByGroup[String(filterKey.dropFirst(4))] ?? [] }
                if filterKey.hasPrefix("region:") { return nodesByRegion[String(filterKey.dropFirst(7))]?.nodes ?? [] }
                if filterKey.hasPrefix("proto:") { return nodesByProto[String(filterKey.dropFirst(6))] ?? [] }
                if filterKey.hasPrefix("grp:") {
                    let gid = String(filterKey.dropFirst(4))
                    let names = Set(customGroups.first(where: { $0.groupId == gid })?.nodeIds ?? [])
                    return allNodes.filter { names.contains($0.name) }
                }
                return allNodes
            }()
            let filtered = sortedNodes(q.isEmpty ? scoped : scoped.filter(nodeMatches))
            if filtered.isEmpty {
                cards.append(p.t(L("没有匹配的节点"), _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10))
            } else {
                let lazyRows = v1LazyIndexedList(count: filtered.count, spacing: 0) { idx in
                    let row = v1NodeRowView(
                        node: filtered[idx], selectedExitName: selectedExitName,
                        isProxyOn: isProxyOn, viewModel: viewModel, palette: p, localeStore: localeStore
                    )
                    return idx > 0 ? flxV2(0, p.div(), row) : row
                }
                cards.append(lazyRows.flxClip().craftElevatedCard(palette: p, cornerRadius: 10))
            }
        } else if allDim == 1 || allDim == 2 {
            let keys = allDim == 1 ? sortedRegionKeys : sortedProtoKeys
            for key in keys {
                let rawList = allDim == 1 ? (nodesByRegion[key]?.nodes ?? []) : (nodesByProto[key] ?? [])
                let allG = sortedNodes(rawList)
                let regionFlag = nodesByRegion[key]?.flag ?? ""
                let title = allDim == 1 ? (regionFlag.isEmpty ? key : "\(regionFlag) \(key)") : key
                let selfHit = q.isEmpty || title.lowercased().contains(q)
                let hits = q.isEmpty ? allG : allG.filter(nodeMatches)
                guard q.isEmpty || selfHit || !hits.isEmpty else { continue }
                let shown = (!q.isEmpty && !selfHit) ? hits : allG
                let grpKey = "__dim_\(allDim)_\(key)"
                let expanded = !viewModel.v1State.collapsedSubGroups.contains(grpKey) || (!q.isEmpty && !selfHit)
                cards.append(v1GroupedNodesCardView(
                    groupKey: grpKey, title: title, nodes: shown, totalCount: allG.count,
                    expanded: expanded, selectedExitName: selectedExitName, isProxyOn: isProxyOn,
                    viewModel: viewModel, palette: p, localeStore: localeStore
                ))
            }
            if cards.isEmpty {
                cards.append(p.t(L("没有匹配的节点"), _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10))
            }
        } else {
            for sub in subs {
                let subAllNodes = sortedNodes(nodesByGroup[sub.group] ?? [])
                let subSelfHit = q.isEmpty || sub.group.lowercased().contains(q) || sub.urlHost.lowercased().contains(q)
                let hitNodes = q.isEmpty ? subAllNodes : subAllNodes.filter(nodeMatches)
                guard q.isEmpty || subSelfHit || !hitNodes.isEmpty else { continue }
                let shownNodes = (!q.isEmpty && !subSelfHit) ? hitNodes : subAllNodes
                let expanded = !viewModel.v1State.collapsedSubGroups.contains(sub.group) || (!q.isEmpty && !subSelfHit && !shownNodes.isEmpty)
                cards.append(v1SubscriptionCardView(
                    sub: sub, nodes: shownNodes, totalCount: subAllNodes.count,
                    isFilteredSubset: !q.isEmpty && !subSelfHit, expanded: expanded,
                    selectedExitName: selectedExitName, isProxyOn: isProxyOn,
                    viewModel: viewModel, palette: p, localeStore: localeStore
                ))
            }
            let manualAll = sortedNodes(manualBucket)
            let manualSelfHit = q.isEmpty || L("手动节点").lowercased().contains(q) || "手动节点".contains(q)
            let manualHit = q.isEmpty ? manualAll : manualAll.filter(nodeMatches)
            if !manualAll.isEmpty && (q.isEmpty || manualSelfHit || !manualHit.isEmpty) {
                let shown = (!q.isEmpty && !manualSelfHit) ? manualHit : manualAll
                let expanded = !viewModel.v1State.collapsedSubGroups.contains("__manual__") || (!q.isEmpty && !manualSelfHit)
                cards.append(v1ManualNodesCardView(
                    nodes: shown, totalCount: manualAll.count, expanded: expanded,
                    selectedExitName: selectedExitName, isProxyOn: isProxyOn,
                    viewModel: viewModel, palette: p, localeStore: localeStore
                ))
            }
            if cards.isEmpty {
                cards.append(p.t(L("没有匹配的订阅或节点"), _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10))
            }
        }

        let scrollBody = flxScroll(.vertical, indicators: false,
            flxLazyVList(alignment: .leading, spacing: 10, cards).flxPad(.bottom, 16)
        ).flxClip().flxFill()

        return flxVL(11, [bar, scrollBody]).flxFill()
    }
}
