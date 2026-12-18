// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Page 5 (`Logs`): Clean mgo-style standalone runtime logs console.
struct LogsView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var selectedFilter: RuntimeLogCategory = .all
    @State private var searchQuery: String = ""
    @State private var didCopy: Bool = false
    @State private var isRefreshHovered: Bool = false
    @State private var expandedLogIds: Set<String> = []

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var filteredEntries: [RuntimeLogEntry] { viewModel.aggregatedLogs(filter: selectedFilter, searchQuery: searchQuery) }

    var body: AnyView {
        flxVList(alignment: .leading, spacing: 14, [headerRow, filterAndSearchRow, logListContainer])
            .flxPad(.top, 38).flxPad(.horizontal, 24).flxPad(.bottom, 20)
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .flxFillBg(palette.stage)
            .flxOnAppear { flxTask { await viewModel.refreshLogs() } }
    }

    private var headerRow: AnyView {
        let entries = filteredEntries
        return flxHList(alignment: .center, spacing: 10, [
            flxHList(spacing: 8, [
                flxText(localeStore.ui("logs.title"), 20, .semibold, palette.textPrimary).flxTrack(-0.35),
                flxText("\(entries.count)", 11.5, .medium, palette.textSecondary, .monospaced)
                    .flxPad(.horizontal, 7).flxFrame(height: 20)
                    .craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5).ltrTechnicalField()
            ]),
            flxSpacer(8),
            CraftBorderedButton(
                title: localeStore.ui("liveconn.open_entry"),
                systemImage: "arrow.left.arrow.right", height: 28, horizontalPadding: 10,
                palette: palette
            ) { viewModel.openLiveConnectionsSheet() },
            _flxPlainBtn(
                flxIcon("arrow.clockwise", 12, .medium, isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 28, height: 28)
                    .craftBoxSurface(fill: isRefreshHovered ? palette.rowHoverFill : palette.cardSurface, border: palette.cardBorder, radius: 7)
            ) { flxTask { await viewModel.refreshLogs() } }.flxHover { isRefreshHovered = $0 },
            CraftBorderedButton(
                title: localeStore.ui(didCopy ? "logs.copied" : "logs.copy"),
                systemImage: didCopy ? "checkmark" : "doc.on.doc", height: 28, horizontalPadding: 10,
                palette: palette, disabled: entries.isEmpty
            ) { copyFilteredLogs() },
            CraftBorderedButton(
                title: localeStore.ui("logs.clear"), systemImage: "trash", destructive: true,
                height: 28, horizontalPadding: 10, palette: palette, disabled: entries.isEmpty
            ) { viewModel.clearLogs() }
        ])
    }

    private var filterAndSearchRow: AnyView {
        var searchItems: [AnyView] = [
            flxIcon("magnifyingglass", 11.5, .regular, palette.textTertiary),
            TextField(localeStore.ui("logs.search_placeholder"), text: $searchQuery)
                .flxPlainTextField().flxSetFont(flxFont(12)).flxFg(palette.textPrimary)
        ]
        if !searchQuery.isEmpty {
            searchItems.append(_flxPlainBtn(flxIcon("xmark.circle.fill", 11, .regular, palette.textTertiary)) { searchQuery = "" })
        }
        return flxHList(spacing: 10, [
            flxHList(spacing: 6, RuntimeLogCategory.allCases.map { cat in
                let active = selectedFilter == cat
                return _flxPlainBtn(
                    flxText(localeStore.ui(filterTitleKey(for: cat)), 11.5, active ? .medium : .regular, active ? palette.chipActiveText : palette.textSecondary)
                        .flxPad(.horizontal, 10).flxFrame(height: 26)
                        .craftCapsuleBg(active ? palette.chipActiveFill : palette.chipInactiveFill)
                ) { selectedFilter = cat }
            }),
            flxSpacer(8),
            flxHList(spacing: 6, searchItems)
                .flxPad(.horizontal, 9).flxFrame(width: 200, height: 28)
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 7, lineWidth: 0.5)
        ])
    }

    private var logListContainer: AnyView {
        let entries = filteredEntries
        if entries.isEmpty { return emptyStateCard }
        var rows: [AnyView] = []
        for (idx, entry) in entries.enumerated() {
            if idx > 0 { rows.append(flxDivider(palette.hairline)) }
            rows.append(logRow(entry))
        }
        return flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 0, rows).flxPad(flxEdge(14, 4)))
            .flxClip().flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
            .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private func logRow(_ entry: RuntimeLogEntry) -> AnyView {
        let hasDetail = (entry.detail?.isEmpty == false)
        let isExpanded = expandedLogIds.contains(entry.id)
        var line: [AnyView] = [
            flxText(LogSanitizer.formatTimestamp(entry.timestampMs), 11, .regular, palette.textTertiary, .monospaced)
                .flxFrame(width: 58, alignment: .leading).ltrTechnicalField(),
            CraftStatusDot(color: categoryDotColor(for: entry.category), size: 5.5),
            flxText(localeStore.ui(sourceBadgeKey(for: entry.source)), 10, .medium, palette.textSecondary)
                .flxPad(.horizontal, 6).flxFrame(height: 18)
                .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 5),
            AnyView(flxText(entry.summary, 12.5, .regular, palette.textPrimary).flxLineLimit(1, trunc: .tail).textSelection(.enabled)),
            flxSpacer(8)
        ]
        if hasDetail {
            line.append(_flxPlainBtn(
                flxIcon(isExpanded ? "chevron.down" : "chevron.right", 9.5, .semibold, palette.textTertiary)
                    .flxFrame(width: 22, height: 22).flxShapeRect()
            ) {
                withAnimation(.easeInOut(duration: 0.14)) {
                    if isExpanded { expandedLogIds.remove(entry.id) } else { expandedLogIds.insert(entry.id) }
                }
            }.flxHelp(localeStore.ui("logs.detail_toggle")))
        }
        var col: [AnyView] = [flxHList(alignment: .center, spacing: 10, line)]
        if isExpanded, let detail = entry.detail, !detail.isEmpty {
            col.append(AnyView(flxText(detail, 11, .regular, palette.textTertiary, .monospaced).flxPad(.leading, 74).textSelection(.enabled)).ltrTechnicalField())
        }
        return flxVList(alignment: .leading, spacing: 6, col).flxPad(.vertical, 9)
    }

    private var emptyStateCard: AnyView {
        flxVList(spacing: 12, [
            flxZList([
                AnyView(flxRR(11).fill(palette.inputFill)).flxFrame(width: 44, height: 44),
                flxIcon("waveform.path.ecg", 18, .light, palette.textSecondary)
            ]),
            flxVList(spacing: 4, [
                flxText(localeStore.ui("logs.empty_title"), 14.5, .semibold, palette.textPrimary),
                flxText(localeStore.ui("logs.empty_hint"), 12, .regular, palette.textSecondary).flxTextAlign(.center).flxFlexFrame(maxWidth: 360)
            ])
        ]).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private func copyFilteredLogs() {
        let text = viewModel.formattedLogsForCopy(filter: selectedFilter, searchQuery: searchQuery)
        guard !text.isEmpty else { return }
        NSPasteboard.general.clearContents(); NSPasteboard.general.setString(text, forType: .string)
        didCopy = true
        flxTask { try? await Task.sleep(nanoseconds: 1_500_000_000); await MainActor.run { didCopy = false } }
    }

    private func filterTitleKey(for category: RuntimeLogCategory) -> String {
        switch category {
        case .all: return "logs.filter_all"; case .connection: return "logs.filter_connection"
        case .rule: return "logs.filter_rule"; case .warning: return "logs.filter_warning"
        }
    }

    private func sourceBadgeKey(for source: RuntimeLogSource) -> String {
        switch source {
        case .connection: return "logs.source_connection"; case .rule: return "logs.source_rule"
        case .audit: return "logs.source_audit"; case .system: return "logs.source_system"
        }
    }

    private func categoryDotColor(for category: RuntimeLogCategory) -> Color {
        switch category {
        case .warning: return palette.statusAmber; case .rule: return palette.accent
        case .all, .connection: return palette.statusGreen
        }
    }
}
