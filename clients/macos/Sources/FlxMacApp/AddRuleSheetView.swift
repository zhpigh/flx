// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

private enum AddRuleStep1Kind: String, CaseIterable, Identifiable {
    case app
    case service
    case website
    case apiEndpoint = "api_endpoint"
    case processTarget = "process_target"

    var id: String { rawValue }
}

/// Wave 16B 2-step zero-regex Add / Edit Rule sheet:
/// Step 1: Choose 1 of 5 natural objects (`App` / `Service` / `Website` / `API / Endpoint` / `App + Target`)
/// Step 2: Choose where it goes (`auto:US` / `auto:JP` / `auto:HK` / `auto:SG` / `auto:fastest` / `direct` / `reject` / node)
struct AddRuleSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var selectedKind: AddRuleStep1Kind = .service
    @State private var installedApps: [InstalledAppInfo] = []
    @State private var isScanningApps: Bool = false
    @State private var appSearchQuery: String = ""
    @State private var selectedApp: InstalledAppInfo?
    @State private var includeChildProcesses: Bool = true
    @State private var selectedServiceId: String = "gemini"
    @State private var websiteInput: String = ""
    @State private var apiEndpointInput: String = ""
    @State private var comboProcessInput: String = ""
    @State private var comboTargetInput: String = ""
    @State private var selectedOutbound: String = "auto:US"
    @State private var didManuallyPickOutbound: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var isEditing: Bool {
        viewModel.editingRule != nil
    }

    private var effectiveServicePacks: [ServicePackSummary] {
        viewModel.servicePacks.isEmpty ? ServicePackSummary.builtinFallbacks : viewModel.servicePacks
    }

    private var parsedWebsitePreview: String {
        RuleTargetFormatter.displayTargetPreview(from: websiteInput)
    }

    private var parsedWebsiteCondition: UserRuleConditionInput? {
        RuleTargetFormatter.parseHostOrCidrCondition(from: websiteInput)
    }

    private var parsedApiEndpoint: ParsedApiEndpoint? {
        RuleTargetFormatter.parseApiEndpoint(from: apiEndpointInput)
    }

    private var parsedComboCondition: UserRuleConditionInput? {
        RuleTargetFormatter.parseProcessAndTargetCondition(
            process: comboProcessInput,
            target: comboTargetInput
        )
    }

    private var comboPreviewHost: String {
        RuleTargetFormatter.extractDisplayHost(from: comboTargetInput)
    }

    private var canSubmit: Bool {
        guard !viewModel.isMutatingRule else { return false }
        switch selectedKind {
        case .app: return selectedApp != nil
        case .service: return !selectedServiceId.isEmpty
        case .website: return parsedWebsiteCondition != nil
        case .apiEndpoint: return parsedApiEndpoint != nil
        case .processTarget: return parsedComboCondition != nil
        }
    }

    var body: AnyView {
        let header = flxV2(4, palette.u(localeStore, isEditing ? "rules.sheet_edit_title" : "rules.sheet_title", _fs(30, 2, 21)).flxTrack(-0.2), palette.u(localeStore, _Uk.rules_sheet_subtitle, _fs(24, 0, 22)))
        var bodyRows: [AnyView] = [
            flxV3(8, palette.u(localeStore, _Uk.rules_step1_label, _fs(23, 2, 22)), kindSelectorStrip, step1KindPanel),
            targetGroupToolbar,
            flxV2(8, palette.u(localeStore, _Uk.rules_step2_label, _fs(23, 2, 22)), outboundPickerButton)
        ]
        if let err = viewModel.lastRuleMutationError, !err.isEmpty {
            bodyRows.append(flxH2(6, palette.ic("xmark.circle.fill", _fs(23, 0, 30)), palette.t(err, _fs(23, 0, 30)).flxLineLimit(2).flxWrap()))
        }
        let footer = flxH3(8, flxSpacer(), AnyView(palette.ub(localeStore, _Uk.add_cancel, nil, _bf(32, 14, 24, false, false)) {
                viewModel.pendingDroppedApp = nil; viewModel.editingRule = nil; viewModel.lastRuleMutationError = nil; dismiss()
            }.keyboardShortcut(.cancelAction)), AnyView(palette.pbt(localeStore.ui(viewModel.isMutatingRule ? "rules.saving" : "rules.save_btn"), nil, _bf(32, 16, 25, false, !canSubmit)) { await saveRuleAndDismiss() }.keyboardShortcut(.defaultAction))).flxPad(.top, 2)
        let scrollBody = flxScroll(.vertical, indicators: false, flxVL(14, bodyRows))
            .flxFlexFrame(maxHeight: 340)
        return flxVL(12, [header, scrollBody, footer])
            .flxPad(20).flxFrame(width: 508).flxFlexFrame(maxHeight: 460).flxFillBg(palette.stage).flxOnAppear(configureInitialState)
    }

    private var step1KindPanel: AnyView {
        switch selectedKind {
        case .app:
            return AnyView(AddRuleAppPickerPanel(
                installedApps: installedApps, isScanningApps: isScanningApps,
                appSearchQuery: $appSearchQuery, selectedApp: $selectedApp,
                includeChildProcesses: $includeChildProcesses, palette: palette, localeStore: localeStore
            ))
        case .service:
            return AnyView(AddRuleServicePackPanel(
                servicePacks: effectiveServicePacks, selectedServiceId: $selectedServiceId,
                palette: palette, localeStore: localeStore
            ) { pack in
                selectedServiceId = pack.id
                viewModel.lastRuleMutationError = nil
                if !didManuallyPickOutbound { selectedOutbound = pack.recommendedTarget }
            })
        case .website:
            return AnyView(AddRuleWebsitePanel(
                websiteInput: $websiteInput, parsedHost: parsedWebsitePreview,
                palette: palette, localeStore: localeStore
            ))
        case .apiEndpoint:
            return AnyView(AddRuleApiEndpointPanel(
                endpointInput: $apiEndpointInput, parsed: parsedApiEndpoint,
                palette: palette, localeStore: localeStore
            ))
        case .processTarget:
            return AnyView(AddRuleProcessTargetPanel(
                installedApps: installedApps, processInput: $comboProcessInput,
                targetInput: $comboTargetInput, previewHost: comboPreviewHost,
                palette: palette, localeStore: localeStore
            ))
        }
    }

    private var targetGroupToolbar: AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let p = palette
        let w = viewModel.v1State.wave2b
        let isApp = (selectedKind == .app || selectedKind == .processTarget)
        let groups = isApp ? w.appGroups : w.addressGroups
        var importEntries: [V1PopEntry] = groups.map { g in
            .item(title: g.name, count: "\(g.items.count)") {
                if isApp {
                    if let first = g.items.first {
                        comboProcessInput = first
                        selectedApp = installedApps.first(where: { $0.name.lowercased().contains(first.lowercased()) })
                            ?? InstalledAppInfo(name: first, executableName: first, bundleId: nil, appPath: "/Applications/\(first).app")
                    }
                } else {
                    websiteInput = g.items.first ?? ""
                    apiEndpointInput = g.items.first ?? ""
                }
            }
        }
        if importEntries.isEmpty { importEntries.append(.section(L("暂无可用分组"))) }
        let canConvert = isApp
            ? !(selectedApp?.name ?? comboProcessInput).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            : !(websiteInput.isEmpty && apiEndpointInput.isEmpty)
        return flxH3(8,
            v1PopMenuButton(entries: importEntries, palette: p, minWidth: 180, accessibilityLabel: L(isApp ? "从应用组导入" : "从地址组导入")) { _ in
                flxH2(4, p.t(L(isApp ? "从应用组导入" : "从地址组导入"), _fs(22, 1, 22)), p.ic("chevron.down", _fs(16, 1, 23)))
                    .flxPadH(9).flxFrame(height: 26).craftBoxSurface(fill: p.btnBg, border: p.btnBorder, radius: 6)
            },
            p.b(L(isApp ? "转为应用组" : "转为地址组"), nil, _bf(26, 9, 22, false, !canConvert)) {
                let rawVal = isApp ? (selectedApp?.name ?? comboProcessInput) : (websiteInput.isEmpty ? apiEndpointInput : websiteInput)
                let clean = rawVal.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !clean.isEmpty else { return }
                let grp = V1TargetGroup(name: clean, isApp: isApp, items: [clean])
                if isApp { w.appGroups.append(grp) } else { w.addressGroups.append(grp) }
                viewModel.v1State.notifyChange()
                viewModel.showToast(V1Copy.f(localeStore, isApp ? "已保存为应用组：{0}" : "已保存为地址组：{0}", clean), tone: .success, logToRuntime: false)
            },
            flxSpacer(4)
        )
    }

    private var kindSelectorStrip: AnyView {
        flxHL(3, AddRuleStep1Kind.allCases.map { AnyView(kindSelectorButton($0)) })
            .flxPad(3)
            .flxBox(palette, 9, 6, 8)
    }

    @inline(never)
    private func kindSelectorButton(_ kind: AddRuleStep1Kind) -> AnyView {
        let isSelected = selectedKind == kind
        let shadowColor: Color = (isSelected && !palette.isDark) ? Color.black.opacity(0.06) : .clear
        return _flxPlainBtn(
            flxFitText(localeStore.ui("rules.kind_\(kind.rawValue)"), size: 11, weight: isSelected ? .semibold : .medium, color: isSelected ? palette.textPrimary : palette.textSecondary, minScale: 0.8)
                .flxFlexFrame(maxWidth: .infinity).flxFrame(height: 26).flxPadH(6)
                .craftBg(isSelected ? palette.cardSurface : .clear, radius: 6)
                .flxShadow(color: shadowColor, radius: 1.5, y: 0.5)
        ) {
            selectedKind = kind; viewModel.lastRuleMutationError = nil
            if (kind == .app || kind == .processTarget) && installedApps.isEmpty { loadInstalledApps() }
        }
    }

    private var outboundPickerButton: AnyView {
        let items = buildRuleOutboundMenuItems(viewModel: viewModel, localeStore: localeStore, currentTarget: selectedOutbound, showRttHint: true) { next in
            didManuallyPickOutbound = true; selectedOutbound = next
        }
        return flxMenu(items, label: flxH3(8, palette.t(RuleVisuals.outboundMenuTitle(for: selectedOutbound, viewModel: viewModel, localeStore: localeStore), _fs(25, 1, 21, 1)), flxSpacer(4), palette.ic("chevron.up.chevron.down", _fs(20, 1, 22))).flxPadH(12).flxFillWLead().flxFrame(height: 34)
        .flxBox(palette, 3, 5, 8))
        .flxShapeRR(8)
    }

    private func configureInitialState() {
        viewModel.lastRuleMutationError = nil
        if let editing = viewModel.editingRule {
            selectedOutbound = editing.outbound
            didManuallyPickOutbound = true
            switch _flxLow(editing.conditionType) {
            case "app_process":
                selectedKind = .app
                let info = InstalledAppInfo(
                    name: editing.note ?? editing.conditionValue,
                    executableName: editing.conditionValue,
                    bundleId: nil,
                    appPath: "/Applications/\(editing.conditionValue).app"
                )
                selectedApp = info
                includeChildProcesses = editing.includeChildren ?? true
                installedApps = [info]
                loadInstalledApps(preserving: info)
            case "service_pack":
                selectedKind = .service
                selectedServiceId = editing.conditionValue
            case "api_endpoint":
                selectedKind = .apiEndpoint
                apiEndpointInput = editing.conditionValue
            case "process_and_target":
                selectedKind = .processTarget
                comboProcessInput = editing.process ?? ""
                comboTargetInput = editing.targetHost ?? ""
                loadInstalledApps()
            default:
                selectedKind = .website
                websiteInput = editing.conditionValue
            }
            return
        }

        if let dropped = viewModel.pendingDroppedApp {
            let info = InstalledAppInfo(
                name: dropped.displayName,
                executableName: dropped.matchIdentifier,
                bundleId: dropped.bundleId,
                appPath: dropped.appPath
            )
            selectedKind = .app
            selectedApp = info
            includeChildProcesses = dropped.includeChildren
            installedApps = [info]
            loadInstalledApps(preserving: info)
        } else {
            selectedKind = .service
            if let first = effectiveServicePacks.first {
                selectedServiceId = first.id
                selectedOutbound = first.recommendedTarget
            }
        }
    }

    private func loadInstalledApps(preserving pinned: InstalledAppInfo? = nil) {
        guard !isScanningApps else { return }
        isScanningApps = true
        Task.detached(priority: .userInitiated) {
            var scanned = InstalledAppsScanner.scanInstalledApps()
            if let pinned, !scanned.contains(where: { $0.matchIdentifier == pinned.matchIdentifier }) {
                scanned.insert(pinned, at: 0)
            }
            let finalApps = scanned
            await MainActor.run {
                installedApps = finalApps
                if selectedApp == nil {
                    selectedApp = pinned ?? finalApps.first
                }
                isScanningApps = false
            }
        }
    }

    private func saveRuleAndDismiss() async {
        let condition: UserRuleConditionInput
        var note: String? = viewModel.editingRule?.note
        switch selectedKind {
        case .app:
            guard let app = selectedApp else { return }
            condition = .appProcess(
                nameOrBundle: app.matchIdentifier,
                includeChildren: includeChildProcesses
            )
            note = app.name
        case .service:
            condition = .servicePack(id: selectedServiceId)
        case .website:
            guard let parsed = parsedWebsiteCondition else { return }
            condition = parsed
        case .apiEndpoint:
            guard let ep = parsedApiEndpoint else { return }
            condition = .apiEndpoint(host: ep.host, port: ep.port, pathPrefix: ep.pathPrefix)
        case .processTarget:
            guard let combo = parsedComboCondition else { return }
            condition = combo
        }

        let ok = await viewModel.upsertRule(
            id: viewModel.editingRule?.id,
            condition: condition,
            outbound: selectedOutbound,
            enabled: viewModel.editingRule?.enabled ?? true,
            note: note
        )
        if ok {
            viewModel.pendingDroppedApp = nil
            viewModel.editingRule = nil
            dismiss()
        }
    }
}
