// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// V1 Proxy Rules view: Rule Group CRUD dropdown, Action Filter, toggleable Probe Hit bar,
/// expandable rule rows with inline action pill dropdown, pinned Fallback Rule modal,
/// GeoSite/GeoIP footer -> Rule DB sheet, and Address/App Group summary.
public struct FlxIosRulesView: View {
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let onOpenRuleDb: () -> Void
    private let onToast: (String) -> Void

    @State private var actionFilter: String = "all"
    @State private var showProbeBar: Bool = false
    @State private var probeInput: String = ""
    @State private var probeResultText: String = ""
    @State private var expandedRuleId: String? = nil
    @State private var showFallbackSheet: Bool = false

    @MainActor public init(
        viewModel: FlxIosViewModel,
        v1Store: FlxIosV1Store = FlxIosV1Store(),
        localeStore: FlxIosLocaleStore? = nil,
        palette: FlxIosPalette,
        onOpenRuleDb: @escaping () -> Void = {},
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.viewModel = viewModel
        self.v1Store = v1Store
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.palette = palette
        self.onOpenRuleDb = onOpenRuleDb
        self.onToast = onToast
    }

    public var body: some View {
        let group = v1Store.activeRuleGroup
        let filteredRules = group.rules.filter { actionFilter == "all" || $0.action == actionFilter }
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                // Rule Group dropdown + Action Filter + Probe toggle
                HStack(spacing: 8) {
                    Menu {
                        ForEach(v1Store.ruleGroups) { grp in
                            Button(grp.name) { v1Store.activeRuleGroupId = grp.id }
                        }
                        Divider()
                        Button("+ " + localeStore.t("新建规则组", en: "New Rule Group")) {
                            v1Store.createRuleGroup(name: localeStore.t("自定义规则组", en: "Custom Group"), duplicateFromId: group.id)
                            onToast(localeStore.t("已创建规则组", en: "Created rule group"))
                        }
                        Button(localeStore.t("恢复默认推荐规则", en: "Restore Default Rules")) {
                            v1Store.ruleGroups = FlxIosRuleGroup.defaultGroups
                            v1Store.activeRuleGroupId = "default"
                            onToast(localeStore.t("已恢复默认规则", en: "Restored default rules"))
                        }
                    } label: {
                        HStack(spacing: 4) {
                            Text(group.name).font(.system(size: 13, weight: .semibold))
                            Image(systemName: "chevron.down").font(.system(size: 10))
                        }
                        .padding(.horizontal, 10).frame(height: 32)
                        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(palette.textPrimary.color)
                    }

                    Menu {
                        Button(localeStore.t("全部动作", en: "All Actions")) { actionFilter = "all" }
                        Button(localeStore.t("代理", en: "Proxy")) { actionFilter = "proxy" }
                        Button(localeStore.t("直连", en: "Direct")) { actionFilter = "direct" }
                        Button(localeStore.t("阻断", en: "Reject")) { actionFilter = "reject" }
                    } label: {
                        HStack(spacing: 4) {
                            Text(actionFilterLabel).font(.system(size: 12))
                            Image(systemName: "chevron.down").font(.system(size: 9.5))
                        }
                        .padding(.horizontal, 9).frame(height: 32)
                        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(palette.textSecondary.color)
                    }

                    Spacer()
                    Button(action: { showProbeBar.toggle() }) {
                        Text(localeStore.t("探测", en: "Probe"))
                            .font(.system(size: 12, weight: .medium))
                            .padding(.horizontal, 10).frame(height: 32)
                            .background(showProbeBar ? palette.accent.color : palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                            .foregroundColor(showProbeBar ? palette.accentContrast.color : palette.textPrimary.color)
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }

                if showProbeBar {
                    HStack(spacing: 8) {
                        TextField(localeStore.t("输入域名或 URL 探测命中规则...", en: "Probe domain or URL..."), text: $probeInput)
                            .font(.system(size: 13, design: .monospaced)).padding(8)
                            .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                        Button(localeStore.t("测试", en: "Test")) {
                            let res = viewModel.evaluateRuleLocally(target: probeInput)
                            probeResultText = "\(res.matchedLayer.rawValue) -> \(res.resolvedOutbound)"
                        }
                        .font(.system(size: 12, weight: .semibold)).padding(.horizontal, 12).frame(height: 34)
                        .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(palette.accentContrast.color)
                        .buttonStyle(FlxIosPressFeedbackStyle())
                    }
                    if !probeResultText.isEmpty {
                        Text(probeResultText).font(.system(size: 11.5, design: .monospaced)).foregroundColor(palette.statusSuccess.color)
                    }
                }

                // Expandable Rule Rows with inline action pill dropdown
                ForEach(filteredRules) { rule in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 8) {
                            Button(action: { expandedRuleId = expandedRuleId == rule.id ? nil : rule.id }) {
                                HStack(spacing: 6) {
                                    Image(systemName: FlxIosMobileUiSpec.chevronSymbol(isExpanded: expandedRuleId == rule.id))
                                        .font(.system(size: 10.5)).foregroundColor(palette.textMuted.color)
                                    Text(rule.name).font(.system(size: 13.5, weight: .medium)).foregroundColor(palette.textPrimary.color)
                                }
                            }
                            .buttonStyle(FlxIosPressFeedbackStyle())
                            Spacer()
                            Menu {
                                Button(localeStore.t("代理", en: "Proxy")) { v1Store.setRuleAction(ruleId: rule.id, action: "proxy") }
                                Button(localeStore.t("直连", en: "Direct")) { v1Store.setRuleAction(ruleId: rule.id, action: "direct") }
                                Button(localeStore.t("阻断", en: "Reject")) { v1Store.setRuleAction(ruleId: rule.id, action: "reject") }
                            } label: {
                                HStack(spacing: 3) {
                                    Text(actionLabel(rule.action)).font(.system(size: 11.5, weight: .medium))
                                    Image(systemName: "chevron.down").font(.system(size: 9))
                                }
                                .padding(.horizontal, 8).frame(height: 26)
                                .background(palette.bgSubtle.color, in: Capsule())
                                .foregroundColor(palette.textPrimary.color)
                            }
                        }
                        if expandedRuleId == rule.id {
                            Text(rule.addresses.joined(separator: " · "))
                                .font(.system(size: 11.5, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                        }
                    }
                    .padding(12)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 9))
                    .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
                }

                // Pinned Fallback Rule Row -> Fallback Modal
                Button(action: { showFallbackSheet = true }) {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(localeStore.t("兜底规则", en: "Fallback Rule"))
                                .font(.system(size: 13.5, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                            Text(localeStore.t("以上规则均未命中时的默认去向", en: "Default action when no rule matches"))
                                .font(.system(size: 11.5)).foregroundColor(palette.textSecondary.color)
                        }
                        Spacer()
                        Text(actionLabel(v1Store.fallbackRule.action))
                            .font(.system(size: 12, weight: .medium))
                            .padding(.horizontal, 9).padding(.vertical, 4)
                            .background(palette.bgSubtle.color, in: Capsule())
                            .foregroundColor(palette.textPrimary.color)
                    }
                    .padding(12)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 9))
                    .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
                }
                .buttonStyle(FlxIosPressFeedbackStyle())

                // GeoSite / GeoIP Footer -> Rule DB Sheet
                Button(action: onOpenRuleDb) {
                    HStack {
                        Text("GeoSite / GeoIP · \(v1Store.ruleDb.geoVersion)")
                            .font(.system(size: 12, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                        Spacer()
                        Text(localeStore.t("管理规则库", en: "Rule DB") + " ›")
                            .font(.system(size: 12, weight: .medium)).foregroundColor(palette.textPrimary.color)
                    }
                    .padding(12)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 9))
                    .overlay(RoundedRectangle(cornerRadius: 9).strokeBorder(palette.borderHairline.color, lineWidth: 0.5))
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .padding(.bottom, 24)
        }
        .background(palette.bgCanvas.color)
        .sheet(isPresented: $showFallbackSheet) { fallbackSheet }
    }

    private var fallbackSheet: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(localeStore.t("兜底规则", en: "Fallback Rule")).font(.system(size: 17, weight: .semibold)).foregroundColor(palette.textPrimary.color)
            HStack(spacing: 6) {
                ForEach(["proxy", "direct", "reject"], id: \.self) { act in
                    Button(actionLabel(act)) { v1Store.fallbackRule.action = act }
                        .frame(maxWidth: .infinity, minHeight: 36)
                        .background(v1Store.fallbackRule.action == act ? palette.accent.color : palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(v1Store.fallbackRule.action == act ? palette.accentContrast.color : palette.textPrimary.color)
                }
            }
            if v1Store.fallbackRule.action == "proxy" {
                Text(localeStore.t("节点策略", en: "Node Strategy")).font(.system(size: 12.5, weight: .medium)).foregroundColor(palette.textSecondary.color)
                HStack(spacing: 6) {
                    ForEach(FlxNodeStrategy.allCases) { strat in
                        Button(stratLabel(strat)) { v1Store.fallbackRule.strategy = strat }
                            .frame(maxWidth: .infinity, minHeight: 34)
                            .background(v1Store.fallbackRule.strategy == strat ? palette.bgSegActive.color : palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 7))
                            .foregroundColor(palette.textPrimary.color)
                    }
                }
            }
            Spacer()
            Button(localeStore.t("保存", en: "Save")) {
                v1Store.recordAudit(action: "rules.fallback_set", detail: v1Store.fallbackRule.action)
                onToast(localeStore.t("兜底规则已保存", en: "Fallback rule saved"))
                showFallbackSheet = false
            }
            .frame(maxWidth: .infinity, minHeight: 42)
            .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 9))
            .foregroundColor(palette.accentContrast.color)
        }
        .padding(16)
        .background(palette.bgCanvas.color)
    }

    private func actionLabel(_ act: String) -> String {
        switch act {
        case "direct": return localeStore.t("直连", en: "Direct")
        case "reject": return localeStore.t("阻断", en: "Reject")
        default: return localeStore.t("代理", en: "Proxy")
        }
    }

    private func stratLabel(_ strat: FlxNodeStrategy) -> String {
        switch strat {
        case .fastest: return localeStore.t("速度优先", en: "Fastest")
        case .failover: return localeStore.t("故障转移", en: "Failover")
        case .random: return localeStore.t("随机均衡", en: "Load Balance")
        }
    }

    private var actionFilterLabel: String {
        actionFilter == "all" ? localeStore.t("全部", en: "All") : actionLabel(actionFilter)
    }
}
#endif
