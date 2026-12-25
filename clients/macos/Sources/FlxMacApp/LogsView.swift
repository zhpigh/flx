// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import AppKit
import FlxClientCore
import SwiftUI

/// Page 5 (`Logs`): Clean mgo-style standalone runtime logs console.
@MainActor @inline(never)
func LogsView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let palette = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let allCats = Array(RuntimeLogCategory.allCases)
    return _flxBagState { bag in
        let b = bag.wrappedValue
        let catIdx = min(allCats.count - 1, max(0, b.i & 3))
        let selectedFilter = allCats[catIdx]
        let didCopy = (b.i & 4) != 0
        let isRefreshHovered = (b.i & 8) != 0
        let entries = viewModel.aggregatedLogs(filter: selectedFilter, searchQuery: b.s0)

        let searchBinding = Binding<String>(get: { bag.wrappedValue.s0 }, set: { bag.wrappedValue.s0 = $0 })
        let headerRow = flxH5(10,
            flxH2(8, palette.u(localeStore, _Uk.logs_title, _fs(40, 2, 21)).flxTrack(-0.35), palette.m("\(entries.count)", _fs(23, 1, 22))
                .flxPadH(7).flxFrame(height: 20).craftCapsuleSurface(fill: palette.badgeFill, border: palette.badgeBorder, lineWidth: 0.5).ltrTechnicalField()),
            flxSpacer(8),
            _flxPlainTask(
                flxIcon("arrow.clockwise", 12, .medium, isRefreshHovered ? palette.textPrimary : palette.textSecondary)
                    .flxFrame(width: 28, height: 28)
                    .craftBoxSurface(fill: isRefreshHovered ? palette.rowHoverFill : palette.cardSurface, border: palette.cardBorder, radius: 7)
            ) { await viewModel.refreshLogs() }.flxHover { h in bag.wrappedValue.i = h ? (bag.wrappedValue.i | 8) : (bag.wrappedValue.i & ~8) },
            palette.b(localeStore.ui(didCopy ? _Uk.logs_copied : _Uk.logs_copy), didCopy ? "checkmark" : "doc.on.doc", _bf(28, 10, 24, false, entries.isEmpty)) {
                let text = viewModel.formattedLogsForCopy(filter: selectedFilter, searchQuery: bag.wrappedValue.s0)
                guard !text.isEmpty else { return }
                NSPasteboard.general.clearContents(); NSPasteboard.general.setString(text, forType: .string)
                bag.wrappedValue.i |= 4
                flxTask { try? await Task.sleep(nanoseconds: 1_500_000_000); await MainActor.run { bag.wrappedValue.i &= ~4 } }
            },
            palette.ub(localeStore, _Uk.logs_clear, "trash", _bf(28, 10, 24, true, entries.isEmpty)) { viewModel.clearLogs() }
        )

        var searchItems: [AnyView] = [
            palette.ic("magnifyingglass", _fs(23, 0, 23)),
            flxTextField(localeStore.ui(_Uk.logs_search_placeholder), text: searchBinding, color: palette.textPrimary)
        ]
        if !b.s0.isEmpty {
            searchItems.append(_flxPlainBtn(palette.ic("xmark.circle.fill", _fs(22, 0, 23))) { bag.wrappedValue.s0 = "" })
        }
        let filterAndSearchRow = flxH3(10, flxHL(6, allCats.indices.map { idx in
            let cat = allCats[idx]
            let active = idx == catIdx
            let fk: Int = cat == .all ? _Uk.logs_filter_all : (cat == .connection ? _Uk.logs_filter_connection : (cat == .rule ? _Uk.logs_filter_rule : _Uk.logs_filter_warning))
            return _flxPlainBtn(
                flxText(localeStore.ui(fk), 11.5, active ? .medium : .regular, active ? palette.chipActiveText : palette.textSecondary)
                    .flxPadH(10).flxFrame(height: 26).craftCapsuleBg(active ? palette.chipActiveFill : palette.chipInactiveFill)
            ) { bag.wrappedValue.i = (bag.wrappedValue.i & ~3) | idx }
        }), flxSpacer(8), flxHL(6, searchItems).flxPadH(9).flxFrame(width: 200, height: 28).flxBox(palette, 9, 6, 7))

        let logListContainer: AnyView
        if entries.isEmpty {
            logListContainer = flxVC2(12, flxZList([
                AnyView(flxRR(11).fill(palette.inputFill)).flxFrame(width: 44, height: 44),
                palette.ic("waveform.path.ecg", _fs(36, 4, 22))
            ]), flxVC2(4, palette.u(localeStore, _Uk.logs_empty_title, _fs(29, 2, 21)), palette.u(localeStore, _Uk.logs_empty_hint, _fs(24, 0, 22)).flxTextAlign(.center).flxFlexFrame(maxWidth: 360))).flxFill().flxCard(palette)
        } else {
            var rows: [AnyView] = []
            for (idx, entry) in entries.enumerated() {
                if idx > 0 { rows.append(palette.div()) }
                let hasDetail = (entry.detail?.isEmpty == false)
                let isExpanded = b.set.contains(entry.id)
                let dotCol: Color = entry.category == .warning ? palette.statusAmber : (entry.category == .rule ? palette.accent : palette.statusGreen)
                let sk: Int = entry.source == .connection ? _Uk.logs_source_connection : (entry.source == .rule ? _Uk.logs_source_rule : (entry.source == .audit ? _Uk.logs_source_audit : _Uk.logs_source_system))
                var line: [AnyView] = [
                    palette.m(LogSanitizer.formatTimestamp(entry.timestampMs), _fs(22, 0, 23)).flxFrame(width: 58, alignment: .leading).ltrTechnicalField(),
                    CraftStatusDot(color: dotCol, size: 5.5),
                    palette.u(localeStore, sk, _fs(20, 1, 22)).flxPadH(6).flxFrame(height: 18).flxBox(palette, 17, 18, 5),
                    AnyView(palette.t(entry.summary, _fs(25, 0, 21)).flxLineLimit(1, trunc: .tail).textSelection(.enabled)),
                    flxSpacer(8)
                ]
                if hasDetail {
                    line.append(_flxPlainBtn(palette.ic(isExpanded ? "chevron.down" : "chevron.right", _fs(19, 2, 23)).flxFrame(width: 22, height: 22).flxShapeRect()) {
                        withAnimation(.easeInOut(duration: 0.14)) {
                            if isExpanded { bag.wrappedValue.set.remove(entry.id) } else { bag.wrappedValue.set.insert(entry.id) }
                        }
                    }.flxHelp(localeStore.ui(_Uk.logs_detail_toggle)))
                }
                var col: [AnyView] = [flxHL(10, line)]
                if isExpanded, let detail = entry.detail, !detail.isEmpty {
                    col.append(AnyView(palette.m(detail, _fs(22, 0, 23)).flxPad(.leading, 74).textSelection(.enabled)).ltrTechnicalField())
                }
                rows.append(flxVL(6, col).flxPad(.vertical, 9))
            }
            logListContainer = flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 0, rows).flxPad(14, 4)).flxClip().flxFill().flxCard(palette)
        }

        return flxV3(14, headerRow, filterAndSearchRow, logListContainer)
            .flxPad(.top, 38).flxPadH(24).flxPad(.bottom, 20)
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .flxFillBg(palette.stage)
            .flxOnAppearTask { await viewModel.refreshLogs() }
    }
}
#endif
