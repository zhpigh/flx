// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Minimal geometric swatch representing one of the 6 themes (zero emoji).
struct ThemeSwatchDot: View {
    let preference: ThemePreference
    let systemAppearance: EffectiveAppearance
    let activeBorderColor: Color
    let defaultBorderColor: Color
    let isSelected: Bool
    var size: CGFloat = 14

    var body: some View {
        let swatch = preference.previewPalette(systemAppearance: systemAppearance)

        ZStack {
            if preference == .system {
                HStack(spacing: 0) {
                    Rectangle().fill(FlxThemePalette.light.bgCanvas.swiftUIColor)
                    Rectangle().fill(FlxThemePalette.dark.bgCanvas.swiftUIColor)
                }
                .clipShape(Circle())
            } else {
                Circle()
                    .fill(swatch.bgCanvas.swiftUIColor)
                Circle()
                    .fill(swatch.accent.swiftUIColor)
                    .frame(width: size * 0.42, height: size * 0.42)
            }
        }
        .frame(width: size, height: size)
        .overlay(
            Circle()
                .strokeBorder(
                    isSelected ? activeBorderColor : defaultBorderColor,
                    lineWidth: isSelected ? 1.5 : 1
                )
        )
    }
}

/// Restrained 6-theme grid selector for `DockedInspectorView` (instant apply, zero Save button).
/// Directly observes `themeController` and `localeStore` (matching `MenuBarThemeStripView`).
struct InspectorThemeSelectorView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    private let columns = [
        GridItem(.flexible(), spacing: 8),
        GridItem(.flexible(), spacing: 8)
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(localeStore.ui("prefs.theme"))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)

            LazyVGrid(columns: columns, spacing: 8) {
                ForEach(ThemePreference.allCases) { pref in
                    let isSelected = themeController.preference == pref
                    Button {
                        Task { await viewModel.setThemePreference(pref) }
                    } label: {
                        HStack(spacing: 8) {
                            ThemeSwatchDot(
                                preference: pref,
                                systemAppearance: themeController.systemAppearance,
                                activeBorderColor: palette.accent.swiftUIColor,
                                defaultBorderColor: palette.borderStrong.swiftUIColor,
                                isSelected: isSelected,
                                size: 15
                            )

                            Text(localeStore.ui("prefs.theme.\(pref.rawValue)"))
                                .font(.system(size: 12, weight: isSelected ? .medium : .regular))
                                .foregroundStyle(
                                    isSelected
                                        ? palette.textPrimary.swiftUIColor
                                        : palette.textSecondary.swiftUIColor
                                )
                                .lineLimit(1)
                                .minimumScaleFactor(0.88)

                            Spacer(minLength: 2)

                            if isSelected {
                                Image(systemName: "checkmark")
                                    .font(.system(size: 10, weight: .semibold))
                                    .foregroundStyle(palette.accent.swiftUIColor)
                            }
                        }
                        .padding(.horizontal, 10)
                        .frame(height: 34)
                        .background(
                            RoundedRectangle(cornerRadius: 8)
                                .fill(isSelected ? palette.bgRaised.swiftUIColor : palette.bgSubtle.swiftUIColor)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 8)
                                .strokeBorder(
                                    isSelected
                                        ? palette.accent.swiftUIColor
                                        : palette.borderHairline.swiftUIColor,
                                    lineWidth: 1
                                )
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }
}

/// Compact 6-theme swatch strip for `MenuBarPopoverView` (instant apply, zero Save button).
struct MenuBarThemeStripView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        HStack(spacing: 8) {
            Text(localeStore.ui("prefs.theme"))
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .lineLimit(1)

            Spacer(minLength: 4)

            HStack(spacing: 4) {
                ForEach(ThemePreference.allCases) { pref in
                    let isSelected = themeController.preference == pref
                    let label = localeStore.ui("prefs.theme.\(pref.rawValue)")
                    Button {
                        Task { await viewModel.setThemePreference(pref) }
                    } label: {
                        ThemeSwatchDot(
                            preference: pref,
                            systemAppearance: themeController.systemAppearance,
                            activeBorderColor: palette.accent.swiftUIColor,
                            defaultBorderColor: palette.borderStrong.swiftUIColor,
                            isSelected: isSelected,
                            size: 14
                        )
                        .frame(width: 22, height: 22)
                        .background(
                            RoundedRectangle(cornerRadius: 6)
                                .fill(isSelected ? palette.bgRaised.swiftUIColor : .clear)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(label)
                    .accessibilityLabel(label)
                }
            }
        }
    }
}
