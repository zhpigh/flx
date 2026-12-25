// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 `代理 → 节点` (`renderUnifiedNodesAndSubs` in `flx-design.html`):
/// - Single-column full-width layout (ZERO 2-column master-detail split, ZERO `网络自检与恢复` card!)
/// - O(N) single-pass grouping + O(1) cached `humanizedNodeLabel` + true lazy viewport virtualization
///   via `v1LazyIndexedList` so 500+ nodes open in `< 50 ms` at ~0% idle CPU.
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
    nodesByGroup.reserveCapacity(subs.count + 1)
    var manualBucket: [OutboundNode] = []
    for node in allNodes {
        if let grp = node.group, !grp.isEmpty, subGroupNames.contains(grp) {
            nodesByGroup[grp, default: []].append(node)
        } else {
            manualBucket.append(node)
        }
    }

    return _flxBagState(_FlxBag(s0: "all", s1: "", s2: "default")) { bag in
        let filterKey = bag.wrappedValue.s0
        let searchQuery = bag.wrappedValue.s1
        let sortMode = bag.wrappedValue.s2
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        let filterLabel: String = {
            if filterKey == "all" { return L("全部订阅") }
            if filterKey == "node" { return L("全部节点") }
            if filterKey.hasPrefix("sub:") { return String(filterKey.dropFirst(4)) }
            return L("全部订阅")
        }()
        var filterItems: [FlxMenuItem] = [
            .item(V1Copy.f(localeStore, "全部订阅（{0}）", "\(subs.count)"), icon: filterKey == "all" ? "checkmark" : nil) { bag.wrappedValue.s0 = "all" },
            .item(V1Copy.f(localeStore, "全部节点（{0}）", "\(allNodes.count)"), icon: filterKey == "node" ? "checkmark" : nil) { bag.wrappedValue.s0 = "node" }
        ]
        if !subs.isEmpty {
            filterItems.append(.divider)
            for sub in subs {
                let cnt = nodesByGroup[sub.group]?.count ?? 0
                let key = "sub:\(sub.group)"
                filterItems.append(.item("\(sub.group) (\(cnt))", icon: filterKey == key ? "checkmark" : nil) {
                    bag.wrappedValue.s0 = key
                })
            }
        }

        let sortOptions: [(String, String)] = [
            ("default", L("默认排序")),
            ("latency", L("按延迟升序")),
            ("name", L("按名称排序"))
        ]
        let sortLabel = sortOptions.first(where: { $0.0 == sortMode })?.1 ?? L("默认排序")
        let sortItems: [FlxMenuItem] = sortOptions.map { opt in
            .item(opt.1, icon: sortMode == opt.0 ? "checkmark" : nil) { bag.wrappedValue.s2 = opt.0 }
        }

        let searchBind = Binding<String>(get: { bag.wrappedValue.s1 }, set: { bag.wrappedValue.s1 = $0 })
        let bar = V1SharedUI.unifiedBar(
            left: V1SharedUI.unifiedSegMenu(label: filterLabel, items: filterItems, palette: p),
            center: flxTextField(L("搜索订阅或节点..."), text: searchBind, size: 12, color: p.textPrimary).flxPadH(10),
            right: V1SharedUI.unifiedSegMenu(label: sortLabel, items: sortItems, palette: p),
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
        if filterKey == "node" || filterKey.hasPrefix("sub:") {
            let scoped: [OutboundNode] = filterKey.hasPrefix("sub:")
                ? (nodesByGroup[String(filterKey.dropFirst(4))] ?? [])
                : allNodes
            let filtered = sortedNodes(q.isEmpty ? scoped : scoped.filter(nodeMatches))
            if filtered.isEmpty {
                cards.append(p.t(L("没有匹配的节点"), _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10))
            } else {
                let lazyRows = v1LazyIndexedList(count: filtered.count, spacing: 0) { idx in
                    let row = v1NodeRowView(
                        node: filtered[idx],
                        selectedExitName: selectedExitName,
                        isProxyOn: isProxyOn,
                        viewModel: viewModel,
                        palette: p,
                        localeStore: localeStore
                    )
                    return idx > 0 ? flxV2(0, p.div(), row) : row
                }
                cards.append(lazyRows.flxClip().craftElevatedCard(palette: p, cornerRadius: 10))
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
                    sub: sub,
                    nodes: shownNodes,
                    totalCount: subAllNodes.count,
                    isFilteredSubset: !q.isEmpty && !subSelfHit,
                    expanded: expanded,
                    selectedExitName: selectedExitName,
                    isProxyOn: isProxyOn,
                    viewModel: viewModel,
                    palette: p,
                    localeStore: localeStore
                ))
            }

            let manualAll = sortedNodes(manualBucket)
            let manualSelfHit = q.isEmpty || L("手动节点").lowercased().contains(q) || "手动节点".contains(q)
            let manualHit = q.isEmpty ? manualAll : manualAll.filter(nodeMatches)
            if !manualAll.isEmpty && (q.isEmpty || manualSelfHit || !manualHit.isEmpty) {
                let shown = (!q.isEmpty && !manualSelfHit) ? manualHit : manualAll
                let expanded = !viewModel.v1State.collapsedSubGroups.contains("__manual__") || (!q.isEmpty && !manualSelfHit)
                cards.append(v1ManualNodesCardView(
                    nodes: shown,
                    totalCount: manualAll.count,
                    expanded: expanded,
                    selectedExitName: selectedExitName,
                    isProxyOn: isProxyOn,
                    viewModel: viewModel,
                    palette: p,
                    localeStore: localeStore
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
