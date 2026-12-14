// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Docked 360pt right inspector (never a canvas-blocking overlay drawer; toggled via `Cmd+\`).
/// Hosts: Nodes switcher + Import trigger, Mesh & One-Click Self-Heal, Single-URL diagnostics,
/// immutable Audit log, and Preferences (6-mode theme selector + searchable Language Popover +
/// read-only OS system proxy & capture mode status).
struct DockedInspectorView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette
    @State private var showLanguagePopover: Bool = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            tabBar
            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)

            if isStaticSnapshot {
                activeTabContent
                    .padding(viewModel.activeInspectorTab == .mesh ? 16 : 20)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    .clipped()
            } else {
                ScrollView {
                    activeTabContent
                        .padding(20)
                }
            }
        }
        .frame(width: 360)
        .frame(maxHeight: .infinity)
        .background(palette.bgSidebar.swiftUIColor)
        .overlay(alignment: .leading) {
            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(width: 1)
        }
    }

    @ViewBuilder
    private var activeTabContent: some View {
        switch viewModel.activeInspectorTab {
        case .nodes:
            nodesContent
        case .mesh:
            meshAndHealContent
        case .diagnose:
            DiagnoseInspectorSection(
                viewModel: viewModel,
                localeStore: localeStore,
                palette: palette
            )
        case .audit:
            AuditInspectorSection(
                viewModel: viewModel,
                localeStore: localeStore,
                palette: palette
            )
        case .preferences:
            preferencesContent
        }
    }

    private var tabBar: some View {
        HStack(spacing: 2) {
            ForEach(InspectorTab.allCases) { tab in
                let isSelected = viewModel.activeInspectorTab == tab
                Button {
                    viewModel.activeInspectorTab = tab
                } label: {
                    Text(localeStore.ui("inspector.\(tab.rawValue)"))
                        .font(.system(size: 11.5, weight: isSelected ? .semibold : .regular))
                        .foregroundStyle(
                            isSelected
                                ? palette.textPrimary.swiftUIColor
                                : palette.textSecondary.swiftUIColor
                        )
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .padding(.horizontal, 8)
                        .frame(height: 28)
                        .background(
                            RoundedRectangle(cornerRadius: 6)
                                .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
                        )
                }
                .buttonStyle(.plain)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.top, 14)
        .padding(.bottom, 10)
    }

    // MARK: - Nodes Tab

    private var nodesContent: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Text(localeStore.ui("inspector.nodes"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Text("\(viewModel.nodes.count)")
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .ltrTechnicalField()
                Spacer()
                Button {
                    viewModel.isImportSheetPresented = true
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "square.and.arrow.down")
                            .font(.system(size: 11, weight: .regular))
                        Text(localeStore.ui("import.button"))
                            .font(.system(size: 11.5, weight: .medium))
                    }
                    .foregroundStyle(palette.accent.swiftUIColor)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 4)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(palette.accentSubtle.swiftUIColor)
                    )
                }
                .buttonStyle(.plain)
            }

            VStack(alignment: .leading, spacing: 6) {
                ForEach(viewModel.nodes) { node in
                    nodeRow(node)
                }
            }

            SysProxyStatusSection(
                viewModel: viewModel,
                localeStore: localeStore,
                palette: palette
            )
            .padding(.top, 6)
        }
    }

    private func nodeRow(_ node: OutboundNode) -> some View {
        let isSelected = viewModel.status?.selectedOutbound == node.name
        return Button {
            Task { await viewModel.selectNode(node.name) }
        } label: {
            HStack(spacing: 10) {
                Text(AppViewModel.isoCode(for: node.name))
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .foregroundStyle(
                        isSelected
                            ? palette.accent.swiftUIColor
                            : palette.textSecondary.swiftUIColor
                    )
                    .frame(width: 30, height: 22)
                    .background(
                        RoundedRectangle(cornerRadius: 5)
                            .fill(isSelected ? palette.accentSubtle.swiftUIColor : palette.bgSubtle.swiftUIColor)
                    )
                    .ltrTechnicalField()

                VStack(alignment: .leading, spacing: 2) {
                    Text(node.name)
                        .font(.system(size: 13, weight: isSelected ? .medium : .regular))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .lineLimit(1)
                    if !node.server.isEmpty {
                        Text("\(node.server):\(String(node.port))")
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                            .lineLimit(1)
                            .ltrTechnicalField()
                    }
                }

                Spacer()

                Text(node.protocolName.uppercased())
                    .font(.system(size: 10, weight: .medium, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .background(
                        RoundedRectangle(cornerRadius: 4)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                    .ltrTechnicalField()
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    // MARK: - Mesh, Liquid Mesh & One-Click Self-Heal Tab

    private var meshAndHealContent: some View {
        VStack(alignment: .leading, spacing: 11) {
            HStack(spacing: 3) {
                ForEach(MeshSubTab.allCases) { sub in
                    let active = viewModel.meshSubTab == sub
                    let key = sub == .liquid ? "mesh.subtab.liquid" : "mesh.subtab.peers_heal"
                    Button {
                        viewModel.meshSubTab = sub
                    } label: {
                        Text(localeStore.ui(key))
                            .font(.system(size: 11, weight: active ? .semibold : .regular))
                            .foregroundStyle(
                                active
                                    ? palette.textPrimary.swiftUIColor
                                    : palette.textSecondary.swiftUIColor
                            )
                            .lineLimit(1)
                            .frame(maxWidth: .infinity)
                            .frame(height: 26)
                            .background(
                                RoundedRectangle(cornerRadius: 6)
                                    .fill(active ? palette.bgRaised.swiftUIColor : .clear)
                            )
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(palette.bgSubtle.swiftUIColor)
            )

            if viewModel.meshSubTab == .liquid {
                LiquidMeshSectionView(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette
                )
            } else {
                HealInspectorSection(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette
                )
                Rectangle()
                    .fill(palette.borderHairline.swiftUIColor)
                    .frame(height: 1)
                MeshInspectorSection(
                    viewModel: viewModel,
                    localeStore: localeStore,
                    palette: palette
                )
            }
        }
    }

    // MARK: - Preferences Tab (Zero Save Buttons)

    private var preferencesContent: some View {
        VStack(alignment: .leading, spacing: 20) {
            InspectorThemeSelectorView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore,
                palette: palette
            )

            VStack(alignment: .leading, spacing: 8) {
                Text(localeStore.ui("prefs.language"))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)

                Button {
                    showLanguagePopover.toggle()
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "globe")
                            .font(.system(size: 14, weight: .regular))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Text(activeLanguageButtonLabel)
                            .font(.system(size: 13))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .lineLimit(1)
                        Spacer()
                        Image(systemName: "chevron.up.chevron.down")
                            .font(.system(size: 11, weight: .regular))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 8)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                }
                .buttonStyle(.plain)
                .popover(isPresented: $showLanguagePopover, arrowEdge: .bottom) {
                    LanguagePopoverView(
                        viewModel: viewModel,
                        palette: palette,
                        isPresented: $showLanguagePopover
                    )
                }
            }

            Text(localeStore.ui("prefs.autosave_hint"))
                .font(.system(size: 11))
                .foregroundStyle(palette.textMuted.swiftUIColor)

            SysProxyStatusSection(
                viewModel: viewModel,
                localeStore: localeStore,
                palette: palette
            )
        }
    }

    private var activeLanguageButtonLabel: String {
        if localeStore.preference.lowercased() == "system" {
            return localeStore.ui(
                "prefs.language.follow_system",
                params: ["lang": localeStore.detectedSystemEndonym]
            )
        }
        return localeStore.entry(for: localeStore.preference)?.endonym
            ?? localeStore.preference
    }
}
