// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 `代理 → 节点` (`renderUnifiedNodesAndSubs` in `flx-design.html`):
/// - Single-column full-width layout (ZERO 2-column master-detail split, ZERO `网络自检与恢复` card!)
/// - Unified `34pt` search/filter bar: `[全部订阅 ▾ | 搜索订阅或节点... | 默认排序 ▾]`
/// - Expandable subscription cards & child node rows (rendered via `V1ProxyNodeCardsView.swift`)
@MainActor @inline(never)
func V1ProxyNodesView(
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let allNodes = viewModel.routableUserNodes
    let subs = viewModel.subscriptions
    if subs.isEmpty && allNodes.isEmpty {
        return flxVC3(10,
            p.ic("globe", _fs(44, 4, 23)),
            flxVC2(3,
                p.t("暂无订阅或节点", _fs(27, 1, 21)),
                p.t("导入订阅链接或添加单个节点后即可启用代理", _fs(23, 0, 22))
            ),
            p.pb("添加订阅或节点", nil, _bf(30, 14, 24, false, false)) {
                viewModel.lastAddError = nil
                viewModel.isAddSheetPresented = true
            }
        )
        .flxFlexFrame(maxWidth: .infinity)
        .flxPad(24, 52)
        .craftElevatedCard(palette: p, cornerRadius: 10)
    }

    return _flxBagState(_FlxBag(s0: "all", s1: "", s2: "default")) { bag in
        let filterKey = bag.wrappedValue.s0
        let searchQuery = bag.wrappedValue.s1
        let sortMode = bag.wrappedValue.s2
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        let filterLabel: String = {
            if filterKey == "all" { return "全部订阅" }
            if filterKey == "node" { return "全部节点" }
            if filterKey.hasPrefix("sub:") { return String(filterKey.dropFirst(4)) }
            return "全部订阅"
        }()
        var filterItems: [FlxMenuItem] = [
            .item("全部订阅（\(subs.count)）", icon: filterKey == "all" ? "checkmark" : nil) { bag.wrappedValue.s0 = "all" },
            .item("全部节点（\(allNodes.count)）", icon: filterKey == "node" ? "checkmark" : nil) { bag.wrappedValue.s0 = "node" }
        ]
        if !subs.isEmpty {
            filterItems.append(.divider)
            for sub in subs {
                let cnt = allNodes.filter { $0.group == sub.group }.count
                let key = "sub:\(sub.group)"
                filterItems.append(.item("\(sub.group)（\(cnt)）", icon: filterKey == key ? "checkmark" : nil) {
                    bag.wrappedValue.s0 = key
                })
            }
        }

        let sortOptions: [(String, String)] = [
            ("default", "默认排序"),
            ("latency", "按延迟升序"),
            ("name", "按名称排序")
        ]
        let sortLabel = sortOptions.first(where: { $0.0 == sortMode })?.1 ?? "默认排序"
        let sortItems: [FlxMenuItem] = sortOptions.map { opt in
            .item(opt.1, icon: sortMode == opt.0 ? "checkmark" : nil) { bag.wrappedValue.s2 = opt.0 }
        }

        let searchBind = Binding<String>(get: { bag.wrappedValue.s1 }, set: { bag.wrappedValue.s1 = $0 })
        let bar = V1SharedUI.unifiedBar(
            left: V1SharedUI.unifiedSegMenu(label: filterLabel, items: filterItems, palette: p),
            center: flxTextField("搜索订阅或节点...", text: searchBind, size: 12, color: p.textPrimary).flxPadH(10),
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
                ? allNodes.filter { $0.group == String(filterKey.dropFirst(4)) }
                : allNodes
            let filtered = sortedNodes(scoped.filter(nodeMatches))
            if filtered.isEmpty {
                cards.append(p.t("没有匹配的节点", _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10))
            } else {
                var rows: [AnyView] = []
                for (idx, node) in filtered.enumerated() {
                    if idx > 0 { rows.append(p.div()) }
                    rows.append(v1NodeRowView(node: node, viewModel: viewModel, palette: p, localeStore: localeStore))
                }
                cards.append(flxVL(0, rows).flxClip().craftElevatedCard(palette: p, cornerRadius: 10))
            }
        } else {
            let subGroupNames = Set(subs.map(\.group))
            for sub in subs {
                let subAllNodes = sortedNodes(allNodes.filter { $0.group == sub.group })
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
                    viewModel: viewModel,
                    palette: p,
                    localeStore: localeStore
                ))
            }

            let manualAll = sortedNodes(allNodes.filter { g in
                guard let grp = g.group, !grp.isEmpty else { return true }
                return !subGroupNames.contains(grp)
            })
            let manualSelfHit = q.isEmpty || "手动节点".contains(q)
            let manualHit = q.isEmpty ? manualAll : manualAll.filter(nodeMatches)
            if !manualAll.isEmpty && (q.isEmpty || manualSelfHit || !manualHit.isEmpty) {
                let shown = (!q.isEmpty && !manualSelfHit) ? manualHit : manualAll
                let expanded = !viewModel.v1State.collapsedSubGroups.contains("__manual__") || (!q.isEmpty && !manualSelfHit)
                cards.append(v1ManualNodesCardView(
                    nodes: shown,
                    totalCount: manualAll.count,
                    expanded: expanded,
                    viewModel: viewModel,
                    palette: p,
                    localeStore: localeStore
                ))
            }

            if cards.isEmpty {
                cards.append(p.t("没有匹配的订阅或节点", _fs(24, 0, 22)).flxPad(14, 16).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10))
            }
        }

        let scrollBody = flxScroll(.vertical, indicators: false,
            flxVL(10, cards).flxPad(.bottom, 16)
        ).flxClip().flxFill()

        return flxVL(11, [bar, scrollBody]).flxFill()
    }
}
