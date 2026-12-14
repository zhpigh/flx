// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Exact 68pt left navigation rail aligned with macOS physical traffic lights (`8 + 52 + 8`).
/// Monochrome 1.5pt-weight SF Symbols only; zero emoji.
struct LeftNavigationRail: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxThemePalette

    var body: some View {
        VStack(spacing: 0) {
            // Exact 52pt clearance for macOS window traffic lights (8 + 52 + 8 = 68pt rail width)
            Spacer()
                .frame(height: 52)

            // Minimal instrument mark (monochrome SF Symbol)
            Image(systemName: "waveform.path.ecg.rectangle")
                .font(.system(size: 18, weight: .light))
                .foregroundStyle(palette.accent.swiftUIColor)
                .frame(width: 36, height: 36)
                .padding(.bottom, 16)

            VStack(spacing: 8) {
                railButton(
                    symbol: "network",
                    tab: .nodes,
                    helpText: viewModel.localeStore.ui("inspector.nodes")
                )
                railButton(
                    symbol: "point.3.connected.trianglepath.dotted",
                    tab: .mesh,
                    helpText: viewModel.localeStore.ui("inspector.mesh")
                )
                railButton(
                    symbol: "stethoscope",
                    tab: .diagnose,
                    helpText: viewModel.localeStore.ui("inspector.diagnose")
                )
                railButton(
                    symbol: "list.bullet.rectangle.portrait",
                    tab: .audit,
                    helpText: viewModel.localeStore.ui("inspector.audit")
                )
                railButton(
                    symbol: "slider.horizontal.3",
                    tab: .preferences,
                    helpText: viewModel.localeStore.ui("inspector.preferences")
                )
            }

            Spacer()

            // Docked right inspector toggle (Cmd+\)
            Button {
                withAnimation(.easeOut(duration: 0.15)) {
                    viewModel.toggleInspector()
                }
            } label: {
                Image(systemName: "sidebar.right")
                    .font(.system(size: 16, weight: .regular))
                    .foregroundStyle(
                        viewModel.inspectorVisible
                            ? palette.accent.swiftUIColor
                            : palette.textSecondary.swiftUIColor
                    )
                    .frame(width: 36, height: 36)
                    .background(
                        RoundedRectangle(cornerRadius: 8)
                            .fill(viewModel.inspectorVisible ? palette.accentSubtle.swiftUIColor : .clear)
                    )
            }
            .buttonStyle(.plain)
            .help(viewModel.localeStore.ui("inspector.toggle"))
            .padding(.bottom, 16)
        }
        .frame(width: 68)
        .frame(maxHeight: .infinity)
        .background(palette.bgSidebar.swiftUIColor)
        .overlay(alignment: .trailing) {
            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(width: 1)
        }
    }

    private func railButton(symbol: String, tab: InspectorTab, helpText: String) -> some View {
        let isActive = viewModel.inspectorVisible && viewModel.activeInspectorTab == tab
        return Button {
            withAnimation(.easeOut(duration: 0.15)) {
                if viewModel.inspectorVisible && viewModel.activeInspectorTab == tab {
                    viewModel.inspectorVisible = false
                } else {
                    viewModel.openInspector(tab: tab)
                }
            }
        } label: {
            Image(systemName: symbol)
                .font(.system(size: 18, weight: .regular))
                .foregroundStyle(isActive ? palette.accent.swiftUIColor : palette.textSecondary.swiftUIColor)
                .frame(width: 40, height: 36)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(isActive ? palette.accentSubtle.swiftUIColor : .clear)
                )
        }
        .buttonStyle(.plain)
        .help(helpText)
    }
}
