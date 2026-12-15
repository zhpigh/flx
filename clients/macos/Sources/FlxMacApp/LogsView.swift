// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Page 5 (`Logs`): Clean mgo-style standalone runtime logs console:
/// - Level filter capsules (`All / Connections / Rules / Warnings`) + search bar + `Copy` / `Clear`
/// - Monospaced timestamps + strictly sanitized event summaries (zero URL tokens or plaintext passwords)
/// - Aggregates connections, latency probes, rule updates, hot recovery, and audit ledger events
struct LogsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var selectedFilter: RuntimeLogCategory = .all
    @State private var searchQuery: String = ""
    @State private var didCopy: Bool = false
    @State private var isRefreshHovered: Bool = false
    @State private var expandedLogIds: Set<String> = []

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var filteredEntries: [RuntimeLogEntry] {
        viewModel.aggregatedLogs(filter: selectedFilter, searchQuery: searchQuery)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            headerRow
            filterAndSearchRow
            logListContainer
        }
        .padding(.top, 38)
        .padding(.horizontal, 24)
        .padding(.bottom, 20)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(palette.stage)
        .onAppear {
            Task { await viewModel.refreshLogs() }
        }
    }

    // MARK: - Header

    private var headerRow: some View {
        let entries = filteredEntries
        return HStack(alignment: .center, spacing: 10) {
            HStack(spacing: 8) {
                Text(localeStore.ui("logs.title"))
                    .font(.system(size: 20, weight: .semibold))
                    .tracking(-0.35)
                    .foregroundStyle(palette.textPrimary)

                Text("\(entries.count)")
                    .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                    .foregroundStyle(palette.textSecondary)
                    .padding(.horizontal, 7)
                    .frame(height: 20)
                    .background(palette.badgeFill, in: Capsule())
                    .overlay {
                        Capsule()
                            .strokeBorder(palette.badgeBorder, lineWidth: 0.5)
                    }
                    .ltrTechnicalField()
            }

            Spacer(minLength: 8)

            Button {
                Task { await viewModel.refreshLogs() }
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 28, height: 28)
                    .background(
                        isRefreshHovered ? palette.rowHoverFill : palette.cardSurface,
                        in: RoundedRectangle(cornerRadius: 7, style: .continuous)
                    )
                    .overlay {
                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                            .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                    }
            }
            .buttonStyle(.plain)
            .onHover { isRefreshHovered = $0 }

            CraftBorderedButton(
                title: localeStore.ui(didCopy ? "logs.copied" : "logs.copy"),
                systemImage: didCopy ? "checkmark" : "doc.on.doc",
                height: 28,
                horizontalPadding: 10,
                palette: palette,
                disabled: entries.isEmpty
            ) {
                copyFilteredLogs()
            }

            CraftBorderedButton(
                title: localeStore.ui("logs.clear"),
                systemImage: "trash",
                destructive: true,
                height: 28,
                horizontalPadding: 10,
                palette: palette,
                disabled: entries.isEmpty
            ) {
                viewModel.clearLogs()
            }
        }
    }

    // MARK: - Filter Capsules + Search

    private var filterAndSearchRow: some View {
        HStack(spacing: 10) {
            HStack(spacing: 6) {
                ForEach(RuntimeLogCategory.allCases) { category in
                    let active = selectedFilter == category
                    Button {
                        selectedFilter = category
                    } label: {
                        Text(localeStore.ui(filterTitleKey(for: category)))
                            .font(.system(size: 11.5, weight: active ? .medium : .regular))
                            .foregroundStyle(active ? palette.chipActiveText : palette.textSecondary)
                            .padding(.horizontal, 10)
                            .frame(height: 26)
                            .background(
                                active ? palette.chipActiveFill : palette.chipInactiveFill,
                                in: Capsule()
                            )
                    }
                    .buttonStyle(.plain)
                }
            }

            Spacer(minLength: 8)

            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textTertiary)

                TextField(localeStore.ui("logs.search_placeholder"), text: $searchQuery)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textPrimary)

                if !searchQuery.isEmpty {
                    Button {
                        searchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textTertiary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 9)
            .frame(width: 200, height: 28)
            .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .strokeBorder(palette.hairline, lineWidth: 0.5)
            }
        }
    }

    // MARK: - Log Stream Card

    private var logListContainer: some View {
        let entries = filteredEntries
        return Group {
            if entries.isEmpty {
                emptyStateCard
            } else {
                ScrollView(.vertical, showsIndicators: true) {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(entries.enumerated()), id: \.element.id) { idx, entry in
                            if idx > 0 {
                                Rectangle()
                                    .fill(palette.hairline)
                                    .frame(height: 0.5)
                            }
                            logRow(entry)
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 4)
                }
                .clipped()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .craftElevatedCard(palette: palette, cornerRadius: 12)
            }
        }
    }

    private func logRow(_ entry: RuntimeLogEntry) -> some View {
        let hasDetail = (entry.detail?.isEmpty == false)
        let isExpanded = expandedLogIds.contains(entry.id)

        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .center, spacing: 10) {
                Text(LogSanitizer.formatTimestamp(entry.timestampMs))
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(palette.textTertiary)
                    .frame(width: 58, alignment: .leading)
                    .ltrTechnicalField()

                CraftStatusDot(color: categoryDotColor(for: entry.category), size: 5.5)

                Text(localeStore.ui(sourceBadgeKey(for: entry.source)))
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(palette.textSecondary)
                    .padding(.horizontal, 6)
                    .frame(height: 18)
                    .background(palette.badgeFill, in: RoundedRectangle(cornerRadius: 5, style: .continuous))
                    .overlay {
                        RoundedRectangle(cornerRadius: 5, style: .continuous)
                            .strokeBorder(palette.badgeBorder, lineWidth: 0.5)
                    }

                Text(entry.summary)
                    .font(.system(size: 12.5))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .textSelection(.enabled)

                Spacer(minLength: 8)

                if hasDetail {
                    Button {
                        withAnimation(.easeInOut(duration: 0.14)) {
                            if isExpanded {
                                expandedLogIds.remove(entry.id)
                            } else {
                                expandedLogIds.insert(entry.id)
                            }
                        }
                    } label: {
                        Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                            .font(.system(size: 9.5, weight: .semibold))
                            .foregroundStyle(palette.textTertiary)
                            .frame(width: 22, height: 22)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(localeStore.ui("logs.detail_toggle"))
                }
            }

            if isExpanded, let detail = entry.detail, !detail.isEmpty {
                Text(detail)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(palette.textTertiary)
                    .padding(.leading, 74)
                    .textSelection(.enabled)
                    .ltrTechnicalField()
            }
        }
        .padding(.vertical, 9)
    }

    private var emptyStateCard: some View {
        VStack(spacing: 12) {
            ZStack {
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(palette.inputFill)
                    .frame(width: 44, height: 44)
                Image(systemName: "waveform.path.ecg")
                    .font(.system(size: 18, weight: .light))
                    .foregroundStyle(palette.textSecondary)
            }

            VStack(spacing: 4) {
                Text(localeStore.ui("logs.empty_title"))
                    .font(.system(size: 14.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)
                Text(localeStore.ui("logs.empty_hint"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 360)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    // MARK: - Helpers

    private func copyFilteredLogs() {
        let text = viewModel.formattedLogsForCopy(filter: selectedFilter, searchQuery: searchQuery)
        guard !text.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        didCopy = true
        Task {
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            await MainActor.run {
                didCopy = false
            }
        }
    }

    private func filterTitleKey(for category: RuntimeLogCategory) -> String {
        switch category {
        case .all: return "logs.filter_all"
        case .connection: return "logs.filter_connection"
        case .rule: return "logs.filter_rule"
        case .warning: return "logs.filter_warning"
        }
    }

    private func sourceBadgeKey(for source: RuntimeLogSource) -> String {
        switch source {
        case .connection: return "logs.source_connection"
        case .rule: return "logs.source_rule"
        case .audit: return "logs.source_audit"
        case .system: return "logs.source_system"
        }
    }

    private func categoryDotColor(for category: RuntimeLogCategory) -> Color {
        switch category {
        case .warning: return palette.statusAmber
        case .rule: return palette.accent
        case .all, .connection: return palette.statusGreen
        }
    }
}
