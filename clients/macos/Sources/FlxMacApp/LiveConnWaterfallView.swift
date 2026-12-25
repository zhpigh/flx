// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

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
    flxVC2(12, flxZList([
            AnyView(flxRR(11).fill(p.inputFill)).flxFrame(width: 44, height: 44),
            p.ic(symbol, _fs(36, 4, 22))
        ]), flxVC2(4, p.u(localeStore, titleKey, _fs(28, 2, 21)), p.u(localeStore, hintKey, _fs(24, 0, 22))
                .flxTextAlign(.center)
                .flxFlexFrame(maxWidth: 380)))
    .flxFlexFrame(maxWidth: .infinity)
    .flxPad(20, 44)
    .flxCard(p)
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
        flxH2(6, p.ic("slider.horizontal.3", _fs(21, 1, 22)), p.n(localeStore.ui(_Uk.waterfall_rules_badge, "rewrite", "\(rewriteCount)", "mock", "\(mockCount)"), _fs(23, 1, 22, 1)))
        .flxPadH(10)
        .flxFrame(height: 28)
        .flxBox(p, 17, 18, 7)
    ]

    if let snap, snap.isTruncated {
        leftItems.append(
            p.n(localeStore.ui(_Uk.waterfall_bounded_notice, "shown", "\(snap.entries.count)", "total", "\(snap.totalCapturedCount)"), _fs(21, 0, 23, 1))
        )
    }

    var searchItems: [AnyView] = [
        p.ic("magnifyingglass", _fs(23, 0, 23)),
        flxTextField(localeStore.ui(_Uk.liveconn_search_placeholder), text: searchBinding, color: p.textPrimary)
    ]
    if !st.searchQuery.isEmpty {
        searchItems.append(_flxPlainBtn(
            p.ic("xmark.circle.fill", _fs(22, 0, 23))
        ) { viewModel.setLiveConnSearchQuery("") })
    }

    let copyHarButton = _flxPlainTask(
        flxIcon("doc.on.doc", 11.5, .regular, exportDisabled ? p.textTertiary : p.textSecondary)
            .flxFrame(width: 28, height: 28)
            .flxBox(p, 3, 5, 8)
            .flxShapeRR(8)
    ) {
            guard let result = await viewModel.exportSanitizedHar() else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(result.harJson, forType: .string)
            viewModel.reportHarExportCopied(entryCount: result.entryCount)
        }
    .flxDisabled(exportDisabled)
    .flxHelp(localeStore.ui(_Uk.waterfall_copy_har))
    .flxA11yLabel(localeStore.ui(_Uk.waterfall_copy_har))

    let exportHarButton = p.ubt(localeStore, _Uk.waterfall_export_har, "square.and.arrow.up", _bf(28, 10, 24, false, exportDisabled)) {
            guard let result = await viewModel.exportSanitizedHar() else { return }
            saveSanitizedHarToDisk(result, viewModel: viewModel)
        }

    var toolbarItems = leftItems
    toolbarItems.append(flxSpacer(8))
    toolbarItems.append(
        flxHL(6, searchItems)
            .flxPadH(10).flxFrame(width: 190, height: 28)
            .flxBox(p, 9, 6, 7)
    )
    toolbarItems.append(copyHarButton)
    toolbarItems.append(exportHarButton)
    return flxHL(8, toolbarItems)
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
        let hasSearch = !_flxTrim(st.searchQuery).isEmpty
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
        if idx > 0 { rows.append(p.div()) }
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
    return flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 0, rows).flxPad(12, 4))
        .flxClip()
        .flxFill()
        .flxCard(p)
}
#endif
