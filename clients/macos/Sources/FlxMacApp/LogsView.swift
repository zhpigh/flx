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

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 14) {
            headerRow
            filterAndSearchRow
            logListContainer
        }
        .flxPad(.top, 38)
        .flxPad(.horizontal, 24)
        .flxPad(.bottom, 20)
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .flxFillBg(palette.stage)
        .flxOnAppear {
            Task { await viewModel.refreshLogs() }
        }
    }

    // MARK: - Header

    private var headerRow: AnyView {
        let entries = filteredEntries
        return FlxHStack(alignment: .center, spacing: 10) {
            FlxHStack(spacing: 8) {
                flxText(localeStore.ui("logs.title"), 20, .semibold, palette.textPrimary)
                    .flxTrack(-0.35)

                flxText("\(entries.count)", 11.5, .medium, palette.textSecondary, .monospaced)
                    .flxPad(.horizontal, 7)
                    .flxFrame(height: 20)
                    .craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5)
                    .ltrTechnicalField()
            }

            Spacer(minLength: 8)

            FlxBtn {
                Task { await viewModel.refreshLogs() }
            } label: {
                flxIcon("arrow.clockwise", 12, .medium, isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 28, height: 28)
                    .craftBoxSurface(
                        fill: isRefreshHovered ? palette.rowHoverFill : palette.cardSurface,
                        border: palette.cardBorder,
                        radius: 7
                    )
            }
            .flxHover { isRefreshHovered = $0 }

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

    private var filterAndSearchRow: AnyView {
        AnyView(HStack(spacing: 10) {
            flxHList(spacing: 6, RuntimeLogCategory.allCases.map { category in
                let active = selectedFilter == category
                return FlxBtn {
                    selectedFilter = category
                } label: {
                    flxText(localeStore.ui(filterTitleKey(for: category)), 11.5, active ? .medium : .regular, active ? palette.chipActiveText : palette.textSecondary)
                        .flxPad(.horizontal, 10)
                        .flxFrame(height: 26)
                        .craftCapsuleBg(active ? palette.chipActiveFill : palette.chipInactiveFill)
                }
            })

            Spacer(minLength: 8)

            FlxHStack(spacing: 6) {
                flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary)

                TextField(localeStore.ui("logs.search_placeholder"), text: $searchQuery)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(12))
                    .flxFg(palette.textPrimary)

                if !searchQuery.isEmpty {
                    FlxBtn {
                        searchQuery = ""
                    } label: {
                        flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)
                    }
                }
            }
            .flxPad(.horizontal, 9)
            .flxFrame(width: 200, height: 28)
            .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
        })
    }

    // MARK: - Log Stream Card

    private var logListContainer: AnyView {
        let entries = filteredEntries
        if entries.isEmpty {
            return AnyView(emptyStateCard)
        }
        let rows: [AnyView] = entries.enumerated().flatMap { idx, entry -> [AnyView] in
            idx > 0 ? [flxDivider(palette.hairline), logRow(entry)] : [logRow(entry)]
        }
        return FlxScroll(.vertical, showsIndicators: true) {
            flxLazyVList(spacing: 0, rows)
                .flxPad(flxEdge(14, 4))
        }
        .flxClip()
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private func logRow(_ entry: RuntimeLogEntry) -> AnyView {
        let hasDetail = (entry.detail?.isEmpty == false)
        let isExpanded = expandedLogIds.contains(entry.id)

        return FlxVStack(alignment: .leading, spacing: 6) {
            FlxHStack(alignment: .center, spacing: 10) {
                flxText(LogSanitizer.formatTimestamp(entry.timestampMs), 11, .regular, palette.textTertiary, .monospaced)
                    .flxFrame(width: 58, alignment: .leading)
                    .ltrTechnicalField()

                CraftStatusDot(color: categoryDotColor(for: entry.category), size: 5.5)

                flxText(localeStore.ui(sourceBadgeKey(for: entry.source)), 10, .medium, palette.textSecondary)
                    .flxPad(.horizontal, 6)
                    .flxFrame(height: 18)
                    .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 5)

                flxText(entry.summary, 12.5, .regular, palette.textPrimary)
                    .flxLineLimit(1, trunc: .tail)
                    .textSelection(.enabled)

                Spacer(minLength: 8)

                if hasDetail {
                    FlxBtn {
                        withAnimation(.easeInOut(duration: 0.14)) {
                            if isExpanded {
                                expandedLogIds.remove(entry.id)
                            } else {
                                expandedLogIds.insert(entry.id)
                            }
                        }
                    } label: {
                        flxIcon(isExpanded ? "chevron.down" : "chevron.right", 9.5, .semibold, palette.textTertiary)
                            .flxFrame(width: 22, height: 22)
                            .flxShapeRect()
                    }
                    .flxHelp(localeStore.ui("logs.detail_toggle"))
                }
            }

            if isExpanded, let detail = entry.detail, !detail.isEmpty {
                flxText(detail, 11, .regular, palette.textTertiary, .monospaced)
                    .flxPad(.leading, 74)
                    .textSelection(.enabled)
                    .ltrTechnicalField()
            }
        }
        .flxPad(.vertical, 9)
    }

    private var emptyStateCard: AnyView {
        FlxVStack(spacing: 12) {
            FlxZStack {
                flxRR(11)
                    .fill(palette.inputFill)
                    .flxFrame(width: 44, height: 44)
                flxIcon("waveform.path.ecg", 18, .light, palette.textSecondary)
            }

            FlxVStack(spacing: 4) {
                flxText(localeStore.ui("logs.empty_title"), 14.5, .semibold, palette.textPrimary)
                flxText(localeStore.ui("logs.empty_hint"), 12, .regular, palette.textSecondary)
                    .flxTextAlign(.center)
                    .flxFlexFrame(maxWidth: 360)
            }
        }
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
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
