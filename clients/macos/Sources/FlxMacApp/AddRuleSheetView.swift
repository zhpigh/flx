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
        AnyView(VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                flxText(localeStore.ui(isEditing ? "rules.sheet_edit_title" : "rules.sheet_title"), 15, .semibold, palette.textPrimary)
                    .tracking(-0.2)
                flxText(localeStore.ui("rules.sheet_subtitle"), 12, .regular, palette.textSecondary)
            }

            VStack(alignment: .leading, spacing: 8) {
                flxText(localeStore.ui("rules.step1_label"), 11.5, .semibold, palette.textSecondary)

                kindSelectorStrip
                step1KindPanel
            }

            VStack(alignment: .leading, spacing: 8) {
                flxText(localeStore.ui("rules.step2_label"), 11.5, .semibold, palette.textSecondary)

                outboundPickerButton
            }

            if let err = viewModel.lastRuleMutationError, !err.isEmpty {
                HStack(spacing: 6) {
                    flxIcon("xmark.circle.fill", 11.5, .regular, palette.statusRed)
                    flxText(err, 11.5, .regular, palette.statusRed)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            HStack(spacing: 8) {
                Spacer()

                CraftBorderedButton(
                    title: localeStore.ui("add.cancel"),
                    height: 32,
                    horizontalPadding: 14,
                    palette: palette
                ) {
                    viewModel.pendingDroppedApp = nil
                    viewModel.editingRule = nil
                    viewModel.lastRuleMutationError = nil
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)

                CraftPrimaryButton(
                    title: localeStore.ui(viewModel.isMutatingRule ? "rules.saving" : "rules.save_btn"),
                    height: 32,
                    horizontalPadding: 16,
                    fontSize: 12.5,
                    palette: palette,
                    disabled: !canSubmit
                ) {
                    Task { await saveRuleAndDismiss() }
                }
                .keyboardShortcut(.defaultAction)
            }
            .padding(.top, 2)
        }
        .padding(20)
        .frame(width: 508)
        .background(palette.stage)
        .onAppear(perform: configureInitialState))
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

    private var kindSelectorStrip: AnyView {
        AnyView(HStack(spacing: 3) {
            ForEach(AddRuleStep1Kind.allCases) { kind in
                kindSelectorButton(kind)
            }
        }
        .padding(3)
        .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8))
    }

    private func kindSelectorButton(_ kind: AddRuleStep1Kind) -> some View {
        let isSelected = selectedKind == kind
        let shadowColor: Color = (isSelected && !palette.isDark) ? Color.black.opacity(0.06) : .clear
        return Button {
            selectedKind = kind
            viewModel.lastRuleMutationError = nil
            if (kind == .app || kind == .processTarget) && installedApps.isEmpty {
                loadInstalledApps()
            }
        } label: {
            flxText(localeStore.ui("rules.kind_\(kind.rawValue)"), 11, isSelected ? .semibold : .medium, isSelected ? palette.textPrimary : palette.textSecondary)
                .lineLimit(1)
                .minimumScaleFactor(0.85)
                .frame(maxWidth: .infinity)
                .frame(height: 26)
                .padding(.horizontal, 6)
                .craftBg(isSelected ? palette.cardSurface : .clear, radius: 6)
                .shadow(color: shadowColor, radius: 1.5, x: 0, y: 0.5)
        }
        .buttonStyle(.plain)
    }

    private var outboundPickerButton: some View {
        HStack(spacing: 8) {
            Text(RuleVisuals.outboundMenuTitle(
                for: selectedOutbound,
                viewModel: viewModel,
                localeStore: localeStore
            ))
            .font(flxFont(12.5, .medium))
            .foregroundColor(palette.textPrimary)
            .lineLimit(1)
            Spacer(minLength: 4)
            flxIcon("chevron.up.chevron.down", 10, .medium, palette.textSecondary)
        }
        .padding(.horizontal, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .frame(height: 34)
        .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8, lineWidth: 0.5)
        .overlay {
            Menu {
                RuleOutboundMenuItems(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    currentTarget: selectedOutbound,
                    showRttHint: true
                ) { next in
                    didManuallyPickOutbound = true
                    selectedOutbound = next
                }
            } label: {
                Color.clear
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .contentShape(flxRR(8))
    }

    private func configureInitialState() {
        viewModel.lastRuleMutationError = nil
        if let editing = viewModel.editingRule {
            selectedOutbound = editing.outbound
            didManuallyPickOutbound = true
            switch editing.conditionType.lowercased() {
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
