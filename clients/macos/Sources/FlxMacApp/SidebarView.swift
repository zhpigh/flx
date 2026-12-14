// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Clean 168pt native macOS sidebar with 3 intuitive destinations (Connect, My Devices, Settings)
/// and zero duplicate navigation tabs.
struct SidebarView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            // Reserve clean top space for macOS window traffic lights
            Spacer()
                .frame(height: 44)

            ForEach(AppPage.allCases) { page in
                navRow(page)
            }

            Spacer()

            // Minimal quiet status footer (0 engineering jargon)
            HStack(spacing: 8) {
                Circle()
                    .fill(statusDotColor)
                    .frame(width: 7, height: 7)
                Text(statusLabel)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .lineLimit(1)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 12)
        .frame(width: 168)
        .frame(maxHeight: .infinity)
        .background(palette.bgSidebar.swiftUIColor)
        .overlay(alignment: .trailing) {
            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(width: 1)
        }
    }

    private func navRow(_ page: AppPage) -> some View {
        let isActive = viewModel.activePage == page
        return Button {
            viewModel.selectPage(page)
        } label: {
            HStack(spacing: 9) {
                Image(systemName: iconName(for: page))
                    .font(.system(size: 14, weight: isActive ? .semibold : .regular))
                    .foregroundStyle(
                        isActive
                            ? palette.accent.swiftUIColor
                            : palette.textSecondary.swiftUIColor
                    )
                    .frame(width: 18)

                Text(localeStore.ui(titleKey(for: page)))
                    .font(.system(size: 13.5, weight: isActive ? .semibold : .regular))
                    .foregroundStyle(
                        isActive
                            ? palette.textPrimary.swiftUIColor
                            : palette.textSecondary.swiftUIColor
                    )
                    .lineLimit(1)

                Spacer(minLength: 0)
            }
            .padding(.horizontal, 11)
            .frame(height: 36)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(isActive ? palette.accentSubtle.swiftUIColor : .clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func iconName(for page: AppPage) -> String {
        switch page {
        case .connect: return "paperplane"
        case .devices: return "laptopcomputer.and.iphone"
        case .settings: return "gearshape"
        }
    }

    private func titleKey(for page: AppPage) -> String {
        switch page {
        case .connect: return "nav.connect"
        case .devices: return "nav.devices"
        case .settings: return "nav.settings"
        }
    }

    private var statusDotColor: Color {
        switch viewModel.connectionPhase {
        case .connected:
            return viewModel.isSysProxyEnabled
                ? palette.statusSuccess.swiftUIColor
                : palette.textMuted.swiftUIColor.opacity(0.55)
        case .connecting, .reconnecting:
            return palette.statusAmber.swiftUIColor
        case .offline:
            return palette.statusDanger.swiftUIColor
        }
    }

    private var statusLabel: String {
        switch viewModel.connectionPhase {
        case .connected:
            return localeStore.ui(viewModel.isSysProxyEnabled ? "status.connected" : "status.disconnected")
        case .connecting, .reconnecting:
            return localeStore.ui("status.reconnecting")
        case .offline:
            return localeStore.ui("status.offline")
        }
    }
}
