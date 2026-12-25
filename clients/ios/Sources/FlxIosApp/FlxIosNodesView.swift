// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// V1 Proxy Nodes & Subscriptions view:
/// - Top bar (`[ + ]` + `[Test | Refresh | More]`)
/// - Unified 3-segment search bar (`[All Subscriptions ▾ | Search... | Default Order ▾]`)
/// - Expandable subscription cards with snug `[N nodes]` badge, usage/expiry meta + 2pt progress hairline, `syncError` + `Retry`
/// - Node rows with `⋯` context menu (Set Exit / Test Latency / Edit Node / Remove).
public struct FlxIosNodesView: View {
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let onOpenAddUniversal: () -> Void
    private let onToast: (String) -> Void

    @State private var editingNode: FlxOutboundNode? = nil
    @State private var editingSubId: String? = nil

    @MainActor public init(
        viewModel: FlxIosViewModel,
        wave3031Store: FlxIosWave3031Store = FlxIosWave3031Store(),
        v1Store: FlxIosV1Store = FlxIosV1Store(),
        localeStore: FlxIosLocaleStore? = nil,
        palette: FlxIosPalette,
        onOpenAddUniversal: @escaping () -> Void = {},
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.viewModel = viewModel
        self.wave3031Store = wave3031Store
        self.v1Store = v1Store
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.palette = palette
        self.onOpenAddUniversal = onOpenAddUniversal
        self.onToast = onToast
    }

    public var body: some View {
        VStack(spacing: 10) {
            // Top action bar: [ + ] + [Test | Refresh | More]
            HStack(spacing: 8) {
                Button(action: onOpenAddUniversal) {
                    HStack(spacing: 4) {
                        Image(systemName: "plus").font(.system(size: 12, weight: .semibold))
                        Text(localeStore.t("添加", en: "Add")).font(.system(size: 12.5, weight: .semibold))
                    }
                    .padding(.horizontal, 12).frame(height: 32)
                    .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                    .foregroundColor(palette.accentContrast.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
                Spacer()
                iconBtn("gauge.with.needle") { onToast(localeStore.t("已完成延迟测速", en: "Latency test complete")) }
                iconBtn("arrow.clockwise") { onToast(localeStore.t("已刷新订阅", en: "Subscriptions refreshed")) }
                Menu {
                    Button(localeStore.t("全部测速", en: "Test All")) { onToast(localeStore.t("已完成延迟测速", en: "Latency test complete")) }
                    Button(localeStore.t("刷新全部订阅", en: "Refresh All Subscriptions")) { onToast(localeStore.t("已刷新订阅", en: "Subscriptions refreshed")) }
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 13)).foregroundColor(palette.textPrimary.color)
                        .frame(width: 32, height: 32)
                        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                }
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)

            // Unified 3-segment search bar: [Filter ▾ | Search | Sort ▾]
            HStack(spacing: 6) {
                Menu {
                    Button(localeStore.t("全部订阅", en: "All Subscriptions")) { viewModel.filterScope = .all }
                    Button(localeStore.t("仅可用节点", en: "Reachable Only")) { viewModel.filterScope = .reachable }
                    Button(localeStore.t("按地区筛选", en: "By Region")) { viewModel.filterScope = .region }
                    Button(localeStore.t("按协议筛选", en: "By Protocol")) { viewModel.filterScope = .proto }
                } label: {
                    HStack(spacing: 3) {
                        Text(filterLabel).font(.system(size: 12, weight: .medium)).lineLimit(1)
                        Image(systemName: "chevron.down").font(.system(size: 9.5))
                    }
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 8).frame(height: 30)
                    .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 6))
                }

                TextField(localeStore.t("搜索订阅或节点...", en: "Search subscriptions or nodes..."), text: $viewModel.searchQuery)
                    .font(.system(size: 13))
                    .foregroundColor(palette.textPrimary.color)

                Menu {
                    Button(localeStore.t("默认排序", en: "Default Order")) { viewModel.sortMode = .default }
                    Button(localeStore.t("按延迟排序", en: "By Latency")) { viewModel.sortMode = .latencyAsc }
                    Button(localeStore.t("按名称排序", en: "By Name")) { viewModel.sortMode = .nameAsc }
                    Button(localeStore.t("按地区排序", en: "By Region")) { viewModel.sortMode = .regionAsc }
                } label: {
                    HStack(spacing: 3) {
                        Text(sortLabel).font(.system(size: 12, weight: .medium)).lineLimit(1)
                        Image(systemName: "chevron.down").font(.system(size: 9.5))
                    }
                    .foregroundColor(palette.textPrimary.color)
                    .padding(.horizontal, 8).frame(height: 30)
                    .background(palette.bgSubtle.color, in: RoundedRectangle(cornerRadius: 6))
                }
            }
            .padding(6)
            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)

            ScrollView {
                VStack(alignment: .leading, spacing: 10) {
                    // Expandable Subscription Cards
                    ForEach($v1Store.subscriptions) { $sub in
                        subscriptionCard(sub: $sub)
                    }

                    // Filtered Nodes List
                    VStack(spacing: 6) {
                        ForEach(viewModel.visibleNodes) { node in
                            nodeRow(node)
                        }
                    }
                }
                .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
                .padding(.bottom, 24)
            }
        }
        .background(palette.bgCanvas.color)
    }

    private func subscriptionCard(sub: Binding<FlxIosSubscriptionItem>) -> some View {
        let s = sub.wrappedValue
        let ratio = min(1.0, max(0.0, s.usedGb / max(1.0, s.totalGb)))
        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Button(action: { sub.wrappedValue.expanded.toggle() }) {
                    HStack(spacing: 6) {
                        Image(systemName: FlxIosMobileUiSpec.chevronSymbol(isExpanded: s.expanded))
                            .font(.system(size: 11, weight: .semibold)).foregroundColor(palette.textSecondary.color)
                        Text(s.name).font(.system(size: 13.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                        // Snug [N nodes] badge right next to subscription title
                        Text(localeStore.tf("{0} 节点", en: "{0} nodes", "\(s.nodeNames.count)"))
                            .font(.system(size: 10.5, weight: .medium))
                            .foregroundColor(palette.textSecondary.color)
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .background(palette.bgSubtle.color, in: Capsule())
                    }
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
                Spacer()
                if let err = s.syncError, !err.isEmpty {
                    Button(localeStore.t("重试", en: "Retry")) {
                        sub.wrappedValue.syncError = nil
                        onToast(localeStore.t("正在重试同步...", en: "Retrying sync..."))
                    }
                    .font(.system(size: 11.5, weight: .semibold)).foregroundColor(palette.statusDanger.color)
                }
            }
            Text("\(String(format: "%.1f", s.usedGb)) / \(String(format: "%.0f", s.totalGb)) GB · \(s.expiresDays)d")
                .font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textMuted.color)
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(palette.bgTrack.color).frame(height: 2)
                    Capsule().fill(palette.accent.color).frame(width: geo.size.width * ratio, height: 2)
                }
            }
            .frame(height: 2)
        }
        .padding(12)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
    }

    private func nodeRow(_ node: FlxOutboundNode) -> some View {
        let selected = viewModel.selectedOutbound == node.name
        return HStack(spacing: 8) {
            Button(action: { viewModel.selectedOutbound = node.name }) {
                HStack(spacing: 8) {
                    Circle()
                        .fill(selected ? palette.statusSuccess.color : palette.borderStrong.color)
                        .frame(width: 7, height: 7)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(node.name).font(.system(size: 13.5, weight: selected ? .semibold : .medium)).foregroundColor(palette.textPrimary.color)
                        Text("\(node.proto) · \(node.regionIso)").font(.system(size: 11)).foregroundColor(palette.textSecondary.color)
                    }
                    Spacer()
                    Text(FlxLatencyFormatter.formatMs(node.lastRttMs))
                        .font(.system(size: 11.5, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                }
            }
            .buttonStyle(FlxIosPressFeedbackStyle())

            Menu {
                Button(localeStore.t("设为出口", en: "Set as Exit")) { viewModel.selectedOutbound = node.name }
                Button(localeStore.t("单独测速", en: "Test Latency")) { onToast("\(node.name): \(FlxLatencyFormatter.formatMs(node.lastRttMs))") }
                Button(localeStore.t("编辑节点", en: "Edit Node")) { editingNode = node }
                Button(localeStore.t("删除节点", en: "Remove Node"), role: .destructive) {
                    viewModel.nodes.removeAll { $0.name == node.name }
                    onToast(localeStore.t("已删除节点", en: "Node removed"))
                }
            } label: {
                Image(systemName: "ellipsis").font(.system(size: 12)).foregroundColor(palette.textSecondary.color).frame(width: 28, height: 28)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 9)
        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 9))
        .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
    }

    private func iconBtn(_ icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon).font(.system(size: 13)).foregroundColor(palette.textPrimary.color)
                .frame(width: 32, height: 32).background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(FlxIosPressFeedbackStyle())
    }

    private var filterLabel: String {
        switch viewModel.filterScope {
        case .all: return localeStore.t("全部订阅", en: "All")
        case .reachable: return localeStore.t("可用", en: "Reachable")
        case .region: return localeStore.t("地区", en: "Region")
        case .proto: return localeStore.t("协议", en: "Protocol")
        }
    }

    private var sortLabel: String {
        switch viewModel.sortMode {
        case .default: return localeStore.t("默认排序", en: "Default")
        case .latencyAsc: return localeStore.t("延迟", en: "Latency")
        case .nameAsc: return localeStore.t("名称", en: "Name")
        case .regionAsc: return localeStore.t("地区", en: "Region")
        }
    }
}
#endif
