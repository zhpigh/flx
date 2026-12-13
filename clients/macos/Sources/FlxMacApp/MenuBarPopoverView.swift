// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Compact native macOS MenuBarExtra popover:
/// Shows live status, exit node with monospace ISO badge, quick power toggle,
/// `Rule / Global / Direct` mode capsule, AI lease preemption when active, and window launch.
struct MenuBarPopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let openMainWindow: () -> Void

    var body: some View {
        let palette = themeController.palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight

        VStack(alignment: .leading, spacing: 14) {
            // Header: exit + ISO capsule + status indicator
            HStack(spacing: 8) {
                Circle()
                    .fill(statusColor(palette))
                    .frame(width: 8, height: 8)
                Text(viewModel.status?.selectedOutbound ?? "direct")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Text(AppViewModel.isoCode(for: viewModel.status?.selectedOutbound ?? "direct"))
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .background(
                        RoundedRectangle(cornerRadius: 4)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                    .ltrTechnicalField()
                Spacer()
                if let ver = viewModel.status?.stateVersion {
                    Text("v\(ver)")
                        .font(.system(size: 11, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                        .ltrTechnicalField()
                }
            }

            // Primary toggle button
            Button {
                Task {
                    if viewModel.connectionPhase == .offline {
                        await viewModel.refreshIfChanged(force: true)
                    } else {
                        await viewModel.togglePrimaryPower()
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: viewModel.isProtectedActive ? "power" : "bolt.horizontal")
                        .font(.system(size: 13, weight: .regular))
                    Text(primaryLabel)
                        .font(.system(size: 13, weight: .medium))
                }
                .foregroundStyle(palette.accentContrast.swiftUIColor)
                .frame(maxWidth: .infinity)
                .frame(height: 34)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.accent.swiftUIColor)
                )
            }
            .buttonStyle(.plain)

            // Segmented mode capsule
            HStack(spacing: 2) {
                let currentMode = viewModel.status?.mode ?? .rule
                ForEach(RoutingMode.allCases) { mode in
                    let isSelected = mode == currentMode
                    Button {
                        Task { await viewModel.setMode(mode) }
                    } label: {
                        Text(localeStore.ui("mode.\(mode.rawValue)"))
                            .font(.system(size: 12, weight: isSelected ? .medium : .regular))
                            .foregroundStyle(
                                isSelected
                                    ? palette.textPrimary.swiftUIColor
                                    : palette.textSecondary.swiftUIColor
                            )
                            .frame(maxWidth: .infinity)
                            .frame(height: 28)
                            .background(
                                RoundedRectangle(cornerRadius: 6)
                                    .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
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

            // Active AI lease compact row (empty-state subtraction when 0)
            if viewModel.totalActiveAiGovernanceCount > 0 {
                HStack(spacing: 8) {
                    Circle()
                        .fill(palette.statusAmber.swiftUIColor)
                        .frame(width: 7, height: 7)
                    Text(localeStore.ui(
                        "lease.active_count",
                        params: ["count": "\(viewModel.totalActiveAiGovernanceCount)"]
                    ))
                    .font(.system(size: 12, weight: .medium))
                    .monospacedDigit()
                    .foregroundStyle(palette.statusAmber.swiftUIColor)
                    Spacer()
                    Button(localeStore.ui("lease.preempt")) {
                        Task { await viewModel.preemptAiLeases() }
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(palette.statusAmber.swiftUIColor)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(palette.statusAmberSubtle.swiftUIColor)
                    )
                }
            }

            // Compact 6-theme switcher (instant apply, zero Save button)
            MenuBarThemeStripView(
                viewModel: viewModel,
                themeController: themeController,
                localeStore: localeStore,
                palette: palette
            )

            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)

            // Footer actions
            HStack {
                Button(localeStore.ui("menubar.open_window")) {
                    openMainWindow()
                }
                .buttonStyle(.plain)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary.swiftUIColor)

                Spacer()

                Button(localeStore.ui("menubar.quit")) {
                    NSApp.terminate(nil)
                }
                .buttonStyle(.plain)
                .font(.system(size: 12))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
            }
        }
        .padding(16)
        .frame(width: 296)
        .background(palette.bgElevated.swiftUIColor)
        .environment(\.layoutDirection, layoutDir)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .onAppear {
            Task { await viewModel.refreshIfChanged() }
        }
    }

    private func statusColor(_ palette: FlxThemePalette) -> Color {
        switch viewModel.connectionPhase {
        case .connected:
            return viewModel.isProtectedActive
                ? palette.statusSuccess.swiftUIColor
                : palette.textMuted.swiftUIColor
        case .connecting, .reconnecting:
            return palette.statusAmber.swiftUIColor
        case .offline:
            return palette.statusDanger.swiftUIColor
        }
    }

    private var primaryLabel: String {
        if viewModel.connectionPhase == .offline {
            return localeStore.ui("cta.retry")
        }
        return viewModel.isProtectedActive
            ? localeStore.ui("cta.disconnect")
            : localeStore.ui("cta.connect")
    }
}
