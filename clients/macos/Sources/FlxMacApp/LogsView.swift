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

    private var headerRow: AnyView {
        let entries = filteredEntries
        return AnyView(HStack(alignment: .center, spacing: 10) {
            HStack(spacing: 8) {
                flxText(localeStore.ui("logs.title"), 20, .semibold, palette.textPrimary)
                    .tracking(-0.35)

                flxText("\(entries.count)", 11.5, .medium, palette.textSecondary, .monospaced)
                    .padding(.horizontal, 7)
                    .frame(height: 20)
                    .craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5)
                    .ltrTechnicalField()
            }

            Spacer(minLength: 8)

            Button {
                Task { await viewModel.refreshLogs() }
            } label: {
                flxIcon("arrow.clockwise", 12, .medium, isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .frame(width: 28, height: 28)
                    .craftBoxSurface(
                        fill: isRefreshHovered ? palette.rowHoverFill : palette.cardSurface,
                        border: palette.cardBorder,
                        radius: 7
                    )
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
        })
    }

    // MARK: - Filter Capsules + Search

    private var filterAndSearchRow: AnyView {
        AnyView(HStack(spacing: 10) {
            HStack(spacing: 6) {
                ForEach(RuntimeLogCategory.allCases) { category in
                    let active = selectedFilter == category
                    Button {
                        selectedFilter = category
                    } label: {
                        flxText(localeStore.ui(filterTitleKey(for: category)), 11.5, active ? .medium : .regular, active ? palette.chipActiveText : palette.textSecondary)
                            .padding(.horizontal, 10)
                            .frame(height: 26)
                            .craftCapsuleBg(active ? palette.chipActiveFill : palette.chipInactiveFill)
                    }
                    .buttonStyle(.plain)
                }
            }

            Spacer(minLength: 8)

            HStack(spacing: 6) {
                flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary)

                TextField(localeStore.ui("logs.search_placeholder"), text: $searchQuery)
                    .textFieldStyle(.plain)
                    .font(flxFont(12))
                    .foregroundColor(palette.textPrimary)

                if !searchQuery.isEmpty {
                    Button {
                        searchQuery = ""
                    } label: {
                        flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 9)
            .frame(width: 200, height: 28)
            .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
        })
    }

    // MARK: - Log Stream Card

    private var logListContainer: AnyView {
        let entries = filteredEntries
        if entries.isEmpty {
            return AnyView(emptyStateCard)
        }
        return AnyView(ScrollView(.vertical, showsIndicators: true) {
            LazyVStack(spacing: 0) {
                ForEach(Array(entries.enumerated()), id: \.element.id) { idx, entry in
                    if idx > 0 {
                        flxDivider(palette.hairline)
                    }
                    logRow(entry)
                }
            }
            .padding(flxEdge(14, 4))
        }
        .clipped()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .craftElevatedCard(palette: palette, cornerRadius: 12))
    }

    private func logRow(_ entry: RuntimeLogEntry) -> AnyView {
        let hasDetail = (entry.detail?.isEmpty == false)
        let isExpanded = expandedLogIds.contains(entry.id)

        return AnyView(VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .center, spacing: 10) {
                flxText(LogSanitizer.formatTimestamp(entry.timestampMs), 11, .regular, palette.textTertiary, .monospaced)
                    .frame(width: 58, alignment: .leading)
                    .ltrTechnicalField()

                CraftStatusDot(color: categoryDotColor(for: entry.category), size: 5.5)

                flxText(localeStore.ui(sourceBadgeKey(for: entry.source)), 10, .medium, palette.textSecondary)
                    .padding(.horizontal, 6)
                    .frame(height: 18)
                    .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 5)

                flxText(entry.summary, 12.5, .regular, palette.textPrimary)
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
                        flxIcon(isExpanded ? "chevron.down" : "chevron.right", 9.5, .semibold, palette.textTertiary)
                            .frame(width: 22, height: 22)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(localeStore.ui("logs.detail_toggle"))
                }
            }

            if isExpanded, let detail = entry.detail, !detail.isEmpty {
                flxText(detail, 11, .regular, palette.textTertiary, .monospaced)
                    .padding(.leading, 74)
                    .textSelection(.enabled)
                    .ltrTechnicalField()
            }
        }
        .padding(.vertical, 9))
    }

    private var emptyStateCard: AnyView {
        AnyView(VStack(spacing: 12) {
            ZStack {
                flxRR(11)
                    .fill(palette.inputFill)
                    .frame(width: 44, height: 44)
                flxIcon("waveform.path.ecg", 18, .light, palette.textSecondary)
            }

            VStack(spacing: 4) {
                flxText(localeStore.ui("logs.empty_title"), 14.5, .semibold, palette.textPrimary)
                flxText(localeStore.ui("logs.empty_hint"), 12, .regular, palette.textSecondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 360)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .craftElevatedCard(palette: palette, cornerRadius: 12))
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
