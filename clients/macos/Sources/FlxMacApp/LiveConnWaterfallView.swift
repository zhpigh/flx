// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Shared clean single-focus empty state card for both Connections and Waterfall views.
@MainActor @inline(never)
func LiveConnEmptyStateCard(
    symbol: String,
    titleKey: String,
    hintKey: String,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    flxVList(spacing: 12, [
        flxZList([
            AnyView(flxRR(11).fill(p.inputFill)).flxFrame(width: 44, height: 44),
            flxIcon(symbol, 18, .light, p.textSecondary)
        ]),
        flxVList(spacing: 4, [
            flxText(localeStore.ui(titleKey), 14, .semibold, p.textPrimary),
            flxText(localeStore.ui(hintKey), 12, .regular, p.textSecondary)
                .flxTextAlign(.center)
                .flxFlexFrame(maxWidth: 380)
        ])
    ])
    .flxFlexFrame(maxWidth: .infinity)
    .flxPad(flxEdge(20, 44))
    .craftElevatedCard(palette: p, cornerRadius: 12)
}

/// Top single-layer action toolbar for the Wave 84 traffic waterfall:
/// displays rewrite/mock rule count, search input, 1-click Copy sanitized HAR, and 1-click Export `.har`.
@MainActor @inline(never)
func LiveConnWaterfallToolbar(
    viewModel: AppViewModel,
    localeStore: GlobalLocaleStore,
    palette p: FlxCraftPalette,
    searchBinding: Binding<String>,
    isOffline: Bool
) -> AnyView {
    let st = viewModel.liveConnState
    let snap = st.waterfallSnapshot
    let rewriteCount = snap?.rewriteRuleCount ?? 0
    let mockCount = snap?.mockRuleCount ?? 0
    let hasEntries = !(snap?.entries.isEmpty ?? true)
    let exportDisabled = isOffline || st.isExportingHar || !st.isWaterfallSupported || !hasEntries

    var leftItems: [AnyView] = [
        flxHList(spacing: 6, [
            flxIcon("slider.horizontal.3", 10.5, .medium, p.textSecondary),
            flxNumericText(
                localeStore.ui("waterfall.rules_badge", params: ["rewrite": "\(rewriteCount)", "mock": "\(mockCount)"]),
                11.5, .medium, p.textSecondary
            ).flxLineLimit(1)
        ])
        .flxPad(.horizontal, 10)
        .flxFrame(height: 28)
        .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 7, lineWidth: 0.5)
    ]

    if let snap, snap.isTruncated {
        leftItems.append(
            flxNumericText(
                localeStore.ui("waterfall.bounded_notice", params: [
                    "shown": "\(snap.entries.count)",
                    "total": "\(snap.totalCapturedCount)"
                ]),
                10.5, .regular, p.textTertiary
            ).flxLineLimit(1)
        )
    }

    var searchItems: [AnyView] = [
        flxIcon("magnifyingglass", 11.5, .regular, p.textTertiary),
        TextField(localeStore.ui("liveconn.search_placeholder"), text: searchBinding)
            .flxPlainTextField().flxSetFont(flxFont(12)).flxFg(p.textPrimary)
    ]
    if !st.searchQuery.isEmpty {
        searchItems.append(_flxPlainBtn(
            flxIcon("xmark.circle.fill", 11, .regular, p.textTertiary)
        ) { viewModel.setLiveConnSearchQuery("") })
    }

    let copyHarButton = _flxPlainBtn(
        flxIcon("doc.on.doc", 11.5, .regular, exportDisabled ? p.textTertiary : p.textSecondary)
            .flxFrame(width: 28, height: 28)
            .craftBoxSurface(fill: p.cardSurface, border: p.cardBorder, radius: 8, lineWidth: 0.5)
            .flxShapeRR(8)
    ) {
        flxTask {
            guard let result = await viewModel.exportSanitizedHar() else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(result.harJson, forType: .string)
            viewModel.reportHarExportCopied(entryCount: result.entryCount)
        }
    }
    .flxDisabled(exportDisabled)
    .flxHelp(localeStore.ui("waterfall.copy_har"))
    .flxA11yLabel(localeStore.ui("waterfall.copy_har"))

    let exportHarButton = CraftBorderedButton(
        title: localeStore.ui("waterfall.export_har"),
        systemImage: "square.and.arrow.up",
        height: 28,
        horizontalPadding: 10,
        palette: p,
        disabled: exportDisabled
    ) {
        flxTask {
            guard let result = await viewModel.exportSanitizedHar() else { return }
            saveSanitizedHarToDisk(result, viewModel: viewModel)
        }
    }

    var toolbarItems = leftItems
    toolbarItems.append(flxSpacer(8))
    toolbarItems.append(
        flxHList(spacing: 6, searchItems)
            .flxPad(.horizontal, 10).flxFrame(width: 190, height: 28)
            .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)
    )
    toolbarItems.append(copyHarButton)
    toolbarItems.append(exportHarButton)
    return flxHList(alignment: .center, spacing: 8, toolbarItems)
}

@MainActor
private func saveSanitizedHarToDisk(_ result: CaptureHarExportResult, viewModel: AppViewModel) {
    let panel = NSSavePanel()
    panel.nameFieldStringValue = result.suggestedFilename
    panel.canCreateDirectories = true
    if let harType = UTType(filenameExtension: "har") {
        panel.allowedContentTypes = [harType, .json]
    } else {
        panel.allowedContentTypes = [.json]
    }
    guard panel.runModal() == .OK, let targetUrl = panel.url else { return }
    do {
        try Data(result.harJson.utf8).write(to: targetUrl, options: [.atomic])
        viewModel.reportHarExportSaved(entryCount: result.entryCount)
    } catch {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(result.harJson, forType: .string)
        viewModel.reportHarExportCopied(entryCount: result.entryCount)
    }
}

/// Bounded monochrome traffic waterfall list container with graceful legacy-daemon degradation.
@MainActor @inline(never)
func LiveConnWaterfallListSection(
    viewModel: AppViewModel,
    localeStore: GlobalLocaleStore,
    palette p: FlxCraftPalette,
    isOffline: Bool
) -> AnyView {
    if isOffline {
        return LiveConnEmptyStateCard(
            symbol: "wifi.slash",
            titleKey: "liveconn.offline_title",
            hintKey: "liveconn.offline_hint",
            palette: p,
            localeStore: localeStore
        )
    }
    let st = viewModel.liveConnState
    if !st.isWaterfallSupported {
        return LiveConnEmptyStateCard(
            symbol: "waveform.path.ecg",
            titleKey: "waterfall.empty_unsupported_title",
            hintKey: "waterfall.empty_unsupported_hint",
            palette: p,
            localeStore: localeStore
        )
    }
    let items = viewModel.filteredWaterfallEntries
    if items.isEmpty {
        let hasSearch = !st.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return LiveConnEmptyStateCard(
            symbol: "waveform.path.ecg",
            titleKey: hasSearch ? "liveconn.empty_search_title" : "waterfall.empty_title",
            hintKey: hasSearch ? "liveconn.empty_search_hint" : "waterfall.empty_hint",
            palette: p,
            localeStore: localeStore
        )
    }

    let maxScaleMs = items.compactMap(\.timings.resolvedTotalMs).max()
    var rows: [AnyView] = []
    rows.reserveCapacity(items.count * 2)
    for (idx, entry) in items.enumerated() {
        if idx > 0 { rows.append(flxDivider(p.hairline)) }
        rows.append(AnyView(LiveConnWaterfallRow(
            entry: entry,
            scaleTotalMs: maxScaleMs,
            isReplaying: st.replayingEntryIds.contains(entry.id),
            isOffline: isOffline,
            viewModel: viewModel,
            localeStore: localeStore,
            palette: p
        )))
    }
    return flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 0, rows).flxPad(flxEdge(12, 4)))
        .flxClip()
        .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
        .craftElevatedCard(palette: p, cornerRadius: 12)
}
