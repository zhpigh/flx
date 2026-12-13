// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Anti-lost searchable global language Popover:
/// - Pinned item #1 is always `Follow System ({detectedEndonym})`.
/// - Every language ALWAYS displays its never-translated native endonym so users can
///   recover from any unfamiliar script.
/// - Live search matches native endonyms, English names, and BCP-47 tags across all 200 entries.
struct LanguagePopoverView: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxThemePalette
    @Binding var isPresented: Bool

    @State private var searchQuery: String = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // Search input
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 13, weight: .regular))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                TextField(
                    viewModel.localeStore.ui("prefs.language.search"),
                    text: $searchQuery
                )
                .textFieldStyle(.plain)
                .font(.system(size: 13))
                .foregroundStyle(palette.textPrimary.swiftUIColor)

                if !searchQuery.isEmpty {
                    Button {
                        searchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 13))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(palette.bgSubtle.swiftUIColor)

            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)

            // Scrollable global language list (pinned Follow System + filtered 200 entries)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    if searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        followSystemRow
                        Rectangle()
                            .fill(palette.borderHairline.swiftUIColor)
                            .frame(height: 1)
                            .padding(.vertical, 4)
                    }

                    let filtered = viewModel.localeStore.searchLocales(query: searchQuery)
                    if filtered.isEmpty {
                        Text(viewModel.localeStore.ui("prefs.language.no_match"))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textMuted.swiftUIColor)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 16)
                    } else {
                        ForEach(filtered) { item in
                            languageRow(item)
                        }
                    }
                }
                .padding(6)
            }
            .frame(maxHeight: 360)
        }
        .frame(width: 320)
        .background(palette.bgElevated.swiftUIColor)
    }

    private var followSystemRow: some View {
        let isSelected = viewModel.localeStore.preference.lowercased() == "system"
        let detected = viewModel.localeStore.detectedSystemEndonym
        return Button {
            Task { await viewModel.setLocalePreference("system") }
            isPresented = false
        } label: {
            HStack(spacing: 8) {
                Image(systemName: "globe")
                    .font(.system(size: 14, weight: .regular))
                    .foregroundStyle(isSelected ? palette.accent.swiftUIColor : palette.textSecondary.swiftUIColor)
                Text(viewModel.localeStore.ui("prefs.language.follow_system", params: ["lang": detected]))
                    .font(.system(size: 13, weight: isSelected ? .medium : .regular))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Spacer()
                if isSelected {
                    Image(systemName: "checkmark")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(palette.accent.swiftUIColor)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(
                RoundedRectangle(cornerRadius: 7)
                    .fill(isSelected ? palette.accentSubtle.swiftUIColor : .clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func languageRow(_ entry: GlobalLocaleEntry) -> some View {
        let isSelected = viewModel.localeStore.preference.lowercased() == entry.code.lowercased()
        return Button {
            Task { await viewModel.setLocalePreference(entry.code) }
            isPresented = false
        } label: {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    // Anti-lost invariant: ALWAYS render native endonym untouched
                    Text(entry.endonym)
                        .font(.system(size: 13, weight: isSelected ? .medium : .regular))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .lineLimit(1)
                    Text(entry.englishName)
                        .font(.system(size: 11))
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                        .lineLimit(1)
                }
                Spacer()
                Text(entry.code)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        RoundedRectangle(cornerRadius: 4)
                            .fill(palette.bgSubtle.swiftUIColor)
                    )
                    .ltrTechnicalField()
                if isSelected {
                    Image(systemName: "checkmark")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(palette.accent.swiftUIColor)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(
                RoundedRectangle(cornerRadius: 7)
                    .fill(isSelected ? palette.accentSubtle.swiftUIColor : .clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
