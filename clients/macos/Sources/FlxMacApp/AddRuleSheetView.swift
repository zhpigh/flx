// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

private enum AddRuleStep1Kind: String, CaseIterable, Identifiable {
    case app
    case service
    case website

    var id: String { rawValue }
}

/// Wave 11B 2-step zero-regex Add Rule sheet:
/// Step 1: Choose what to match (`App` / `Service` / `Website`)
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
    @State private var selectedOutbound: String = "auto:US"
    @State private var didManuallyPickOutbound: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var effectiveServicePacks: [ServicePackSummary] {
        viewModel.servicePacks.isEmpty ? Self.fallbackServicePacks : viewModel.servicePacks
    }

    private var parsedWebsitePreview: String {
        RuleTargetFormatter.displayTargetPreview(from: websiteInput)
    }

    private var parsedWebsiteCondition: UserRuleConditionInput? {
        RuleTargetFormatter.parseHostOrCidrCondition(from: websiteInput)
    }

    private var canSubmit: Bool {
        guard !viewModel.isMutatingRule else { return false }
        switch selectedKind {
        case .app: return selectedApp != nil
        case .service: return !selectedServiceId.isEmpty
        case .website: return parsedWebsiteCondition != nil
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localeStore.ui("rules.sheet_title"))
                    .font(.system(size: 15, weight: .semibold))
                    .tracking(-0.2)
                    .foregroundStyle(palette.textPrimary)
                Text(localeStore.ui("rules.sheet_subtitle"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text(localeStore.ui("rules.step1_label"))
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(palette.textSecondary)
                    Spacer()
                    CraftSegmentedControl(
                        options: AddRuleStep1Kind.allCases,
                        selection: selectedKind,
                        label: { localeStore.ui("rules.kind_\($0.rawValue)") },
                        palette: palette,
                        compact: true
                    ) { next in
                        selectedKind = next
                        viewModel.lastRuleMutationError = nil
                        if next == .app && installedApps.isEmpty {
                            loadInstalledApps()
                        }
                    }
                }

                switch selectedKind {
                case .app:
                    AddRuleAppPickerPanel(
                        installedApps: installedApps,
                        isScanningApps: isScanningApps,
                        appSearchQuery: $appSearchQuery,
                        selectedApp: $selectedApp,
                        includeChildProcesses: $includeChildProcesses,
                        palette: palette,
                        localeStore: localeStore
                    )
                case .service:
                    AddRuleServicePackPanel(
                        servicePacks: effectiveServicePacks,
                        selectedServiceId: $selectedServiceId,
                        palette: palette,
                        localeStore: localeStore
                    ) { pack in
                        selectedServiceId = pack.id
                        viewModel.lastRuleMutationError = nil
                        if !didManuallyPickOutbound {
                            selectedOutbound = pack.recommendedTarget
                        }
                    }
                case .website:
                    AddRuleWebsitePanel(
                        websiteInput: $websiteInput,
                        parsedHost: parsedWebsitePreview,
                        palette: palette,
                        localeStore: localeStore
                    )
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                Text(localeStore.ui("rules.step2_label"))
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(palette.textSecondary)

                outboundPickerButton
            }

            if let err = viewModel.lastRuleMutationError, !err.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusRed)
                    Text(err)
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusRed)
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
        .frame(width: 468)
        .background(palette.stage)
        .onAppear(perform: configureInitialState)
    }

    private var outboundPickerButton: some View {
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
            Text(RuleVisuals.outboundMenuTitle(
                for: selectedOutbound,
                viewModel: viewModel,
                localeStore: localeStore
            ))
            .font(.system(size: 12.5, weight: .medium))
            .foregroundStyle(palette.textPrimary)
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .menuStyle(.borderlessButton)
        .padding(.horizontal, 12)
        .frame(height: 34)
        .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(palette.cardBorder, lineWidth: 0.5)
        }
    }

    private func configureInitialState() {
        viewModel.lastRuleMutationError = nil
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
            if let pinned, !scanned.contains(where: { $0.appPath == pinned.appPath }) {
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
        var note: String?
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
        }

        let ok = await viewModel.upsertRule(
            id: nil,
            condition: condition,
            outbound: selectedOutbound,
            enabled: true,
            note: note
        )
        if ok {
            viewModel.pendingDroppedApp = nil
            dismiss()
        }
    }

    private static let fallbackServicePacks: [ServicePackSummary] = [
        ServicePackSummary(id: "gemini", displayName: "Google Gemini", category: "ai", recommendedTarget: "auto:US", domainCount: 11),
        ServicePackSummary(id: "openai", displayName: "OpenAI / ChatGPT", category: "ai", recommendedTarget: "auto:US", domainCount: 7),
        ServicePackSummary(id: "claude", displayName: "Anthropic Claude", category: "ai", recommendedTarget: "auto:US", domainCount: 3),
        ServicePackSummary(id: "tiktok", displayName: "TikTok", category: "media", recommendedTarget: "auto:JP", domainCount: 16),
        ServicePackSummary(id: "netflix", displayName: "Netflix", category: "media", recommendedTarget: "auto:US", domainCount: 8),
        ServicePackSummary(id: "youtube", displayName: "YouTube", category: "media", recommendedTarget: "auto:SG", domainCount: 7),
        ServicePackSummary(id: "github", displayName: "GitHub", category: "developer", recommendedTarget: "auto:fastest", domainCount: 7),
        ServicePackSummary(id: "china_direct", displayName: "China Direct", category: "direct", recommendedTarget: "direct", domainCount: 31),
        ServicePackSummary(id: "sensitive_direct", displayName: "Sensitive Direct (Banking / Gov / LAN)", category: "direct", recommendedTarget: "direct", domainCount: 28)
    ]
}
