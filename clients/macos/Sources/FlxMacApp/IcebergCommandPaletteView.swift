// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Unified `⌘K` dual-mode command palette (`sovereign.dual-iceberg.v1` §3).
/// Mounted strictly inside `MainControlWindow` via SwiftUI `.commands` (zero `addGlobalMonitor` / `CGEventTap`).
struct IcebergCommandPaletteView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxCraftPalette

    @State private var hoveredId: String? = nil

    private var st: Wave54ConfigState { viewModel.icebergState }

    private var queryBinding: Binding<String> {
        Binding(
            get: { viewModel.icebergState.paletteQuery },
            set: { next in
                viewModel.icebergState.paletteQuery = next
                viewModel.icebergState.paletteSelectedIndex = 0
                viewModel.icebergState.paletteExpandedKey = nil
                viewModel.icebergState.paletteAiNotice = nil
                viewModel.icebergState.notifyChange()
            }
        )
    }

    private var editBinding: Binding<String> {
        Binding(
            get: { viewModel.icebergState.paletteEditBuffer },
            set: { next in viewModel.icebergState.paletteEditBuffer = next; viewModel.icebergState.notifyChange() }
        )
    }

    var body: AnyView {
        let p = palette
        let entries = viewModel.filteredIcebergPaletteEntries(query: st.paletteQuery)
        var cardParts: [AnyView] = [
            searchBar(p),
            flxDivider(p.hairline)
        ]
        if let expandedKey = st.paletteExpandedKey,
           let spec = st.specs.first(where: { $0.key == expandedKey }) {
            cardParts.append(inlineEditor(spec: spec, p: p))
        } else {
            cardParts.append(resultsBody(entries: entries, p: p))
        }
        if let err = st.lastErrorBanner, !err.isEmpty {
            cardParts.append(flxDivider(p.hairline))
            cardParts.append(flxHList(spacing: 6, [
                CraftStatusDot(color: p.statusAmber, size: 6),
                flxText(err, 11.5, .regular, p.statusAmber).flxLineLimit(2),
                flxSpacer()
            ]).flxPad(flxEdge(16, 8)))
        }
        cardParts.append(flxDivider(p.hairline))
        cardParts.append(footerBar(p))

        let panel = flxVList(alignment: .leading, spacing: 0, cardParts)
            .flxFrame(width: 580)
            .flxFlexFrame(maxHeight: 480)
            .craftBoxSurface(fill: p.isDark ? Color(hex: 0x212121) : Color.white, border: p.cardBorder, radius: 16, lineWidth: 1)
            .shadow(color: Color.black.opacity(p.isDark ? 0.45 : 0.14), radius: 24, x: 0, y: 12)

        return flxZList(alignment: .top, [
            _flxPlainBtn(
                AnyView(Color.black.opacity(p.isDark ? 0.38 : 0.12)).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
            ) { viewModel.closeCommandPalette() },
            panel.flxPad(.top, 92).flxPad(.horizontal, 16)
        ])
    }

    private func searchBar(_ p: FlxCraftPalette) -> AnyView {
        var row: [AnyView] = [
            flxIcon("magnifyingglass", 14.5, .regular, p.textSecondary),
            AnyView(
                TextField(localeStore.ui("iceberg.cmdk.placeholder"), text: queryBinding)
                    .font(flxFont(14, .regular))
                    .foregroundColor(p.textPrimary)
                    .onSubmit { handleSubmit() }
            ).flxPlainTextField().flxFlexFrame(maxWidth: .infinity)
        ]
        if !st.paletteQuery.isEmpty {
            row.append(_flxPlainBtn(
                flxIcon("xmark.circle.fill", 13, .regular, p.textTertiary).flxFrame(width: 24, height: 24)
            ) {
                st.paletteQuery = ""; st.paletteAiNotice = nil; st.notifyChange()
            })
        }
        row.append(_flxPlainBtn(
            flxText("Esc", 10.5, .medium, p.textSecondary, .monospaced)
                .flxPad(.horizontal, 6).flxFrame(height: 20)
                .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
        ) { viewModel.closeCommandPalette() }.keyboardShortcut(.escape, modifiers: []).flxAny())
        return flxHList(spacing: 10, row).flxPad(.horizontal, 16).flxFrame(height: 48)
    }

    private func resultsBody(entries: [IcebergPaletteEntry], p: FlxCraftPalette) -> AnyView {
        let q = st.paletteQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        var rows: [AnyView] = []
        if q.isEmpty {
            let recentIds = Set(st.recentPaletteIds)
            let recents = entries.filter { recentIds.contains($0.id) }
            let suggested = entries.filter { !recentIds.contains($0.id) }
            if !recents.isEmpty {
                rows.append(sectionLabel("iceberg.cmdk.recent", p))
                for e in recents.prefix(5) { rows.append(entryRow(e, p: p)) }
            }
            if !suggested.isEmpty {
                rows.append(sectionLabel("iceberg.cmdk.suggested", p))
                for e in suggested.prefix(3) { rows.append(entryRow(e, p: p)) }
            }
        } else {
            if !entries.isEmpty {
                rows.append(sectionLabel("iceberg.cmdk.results", p))
                for e in entries.prefix(12) { rows.append(entryRow(e, p: p)) }
            }
            rows.append(aiFallbackRow(query: q, p: p))
        }
        return flxScroll(.vertical, indicators: false,
            flxVList(alignment: .leading, spacing: 2, rows).flxPad(flxEdge(10, 8))
        ).flxFlexFrame(maxHeight: 356)
    }

    private func sectionLabel(_ key: String, _ p: FlxCraftPalette) -> AnyView {
        flxText(localeStore.ui(key), 11, .medium, p.textTertiary).flxPad(.horizontal, 8).flxPad(.top, 6).flxPad(.bottom, 2)
    }

    private func entryRow(_ entry: IcebergPaletteEntry, p: FlxCraftPalette) -> AnyView {
        let isHovered = hoveredId == entry.id
        let isApplied = st.appliedIndicatorKey == entry.id
        switch entry.kind {
        case .setting(let spec):
            let currentVal = viewModel.icebergEffectiveValue(for: spec.key)
            let isModified = st.overrides[spec.key] != nil
            var left: [AnyView] = [
                flxIcon(iconForDomain(spec.domain), 13.5, .regular, p.textSecondary).flxFrame(width: 18),
                flxVList(alignment: .leading, spacing: 1, [
                    flxHList(spacing: 6, [
                        flxText(localeStore.ui(spec.labelKey), 13, .medium, p.textPrimary).flxLineLimit(1),
                        isModified ? CraftStatusDot(color: p.textSecondary, size: 4.5) : AnyView(EmptyView())
                    ]),
                    flxText(localeStore.ui(spec.descKey), 11, .regular, p.textTertiary).flxLineLimit(1)
                ])
            ]
            left.append(flxSpacer(8))
            if isApplied {
                left.append(flxHList(spacing: 4, [
                    CraftStatusDot(color: p.statusGreen, size: 5.5),
                    flxText(localeStore.ui("iceberg.status.applied"), 11, .medium, p.textSecondary)
                ]))
            } else if spec.valueType == .bool {
                left.append(CraftToggleSwitch(isOn: currentVal.boolValue ?? false, activeColor: p.accent, palette: p, compact: true) { next in
                    flxTask { await viewModel.requestIcebergSet(key: spec.key, value: .bool(next), reason: "command palette toggle") }
                })
            } else {
                left.append(flxText(viewModel.formatIcebergValue(currentVal, spec: spec), 12, .medium, p.textSecondary).flxLineLimit(1))
                left.append(flxIcon("chevron.right", 10, .medium, p.textTertiary))
            }
            if isModified {
                left.append(CraftBorderedButton(title: localeStore.ui("iceberg.l2.reset_one"), height: 22, horizontalPadding: 7, palette: p) {
                    flxTask { await viewModel.requestIcebergReset(key: spec.key) }
                })
            }
            return _flxPlainBtn(
                flxHList(spacing: 8, left).flxPad(.horizontal, 10).flxFrame(height: 44)
                    .craftBg(isHovered ? p.rowHoverFill : .clear, radius: 8).flxShapeRR(8)
            ) { activateSetting(spec) }
            .flxHover { hoveredId = $0 ? entry.id : (hoveredId == entry.id ? nil : hoveredId) }

        case .quickAction(let actionId, let icon, let titleKey, let subKey):
            let row = flxHList(spacing: 8, [
                flxIcon(icon, 13.5, .regular, p.textSecondary).flxFrame(width: 18),
                flxText(localeStore.ui(titleKey), 13, .medium, p.textPrimary).flxLineLimit(1),
                flxText(localeStore.ui(subKey), 11, .regular, p.textTertiary).flxLineLimit(1),
                flxSpacer(),
                isApplied
                    ? flxText(localeStore.ui("iceberg.status.applied"), 11, .medium, p.statusGreen)
                    : flxIcon("return", 11, .regular, p.textTertiary)
            ]).flxPad(.horizontal, 10).flxFrame(height: 44).craftBg(isHovered ? p.rowHoverFill : .clear, radius: 8).flxShapeRR(8)
            return _flxPlainBtn(row) { viewModel.runIcebergQuickAction(actionId) }
                .flxHover { hoveredId = $0 ? entry.id : (hoveredId == entry.id ? nil : hoveredId) }
        }
    }

    private func inlineEditor(spec: IcebergCapabilitySpec, p: FlxCraftPalette) -> AnyView {
        let cur = viewModel.icebergEffectiveValue(for: spec.key)
        var parts: [AnyView] = [
            flxHList(spacing: 8, [
                _flxPlainBtn(flxHList(spacing: 4, [
                    flxIcon("chevron.left", 11, .medium, p.textSecondary),
                    flxText(localeStore.ui("iceberg.val.back"), 12, .medium, p.textSecondary)
                ])) { st.paletteExpandedKey = nil; st.notifyChange() },
                flxSpacer(),
                flxText(localeStore.ui(spec.labelKey), 13, .semibold, p.textPrimary),
                flxSpacer(),
                st.overrides[spec.key] != nil
                    ? CraftBorderedButton(title: localeStore.ui("iceberg.l2.reset_one"), height: 24, horizontalPadding: 8, palette: p) {
                        flxTask { await viewModel.requestIcebergReset(key: spec.key); st.paletteExpandedKey = nil; st.notifyChange() }
                    }
                    : AnyView(EmptyView())
            ]),
            flxText(localeStore.ui(spec.descKey), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
        ]
        if spec.valueType == .enum && !spec.enumValues.isEmpty {
            let curStr = cur.stringValue ?? ""
            var opts: [AnyView] = []
            for v in spec.enumValues {
                let selected = curStr == v
                opts.append(_flxPlainBtn(
                    flxHList(spacing: 8, [
                        flxText(viewModel.formatIcebergValue(.string(v), spec: spec), 13, selected ? .semibold : .regular, p.textPrimary),
                        flxSpacer(),
                        selected ? flxIcon("checkmark", 11, .semibold, p.textPrimary) : AnyView(EmptyView())
                    ]).flxPad(.horizontal, 12).flxFrame(height: 36)
                        .craftBoxSurface(fill: selected ? p.rowSelectedFill : p.cardSecondary, border: p.hairline, radius: 8, lineWidth: 0.5)
                ) {
                    flxTask {
                        await viewModel.requestIcebergSet(key: spec.key, value: .string(v), reason: "command palette enum select")
                        st.paletteExpandedKey = nil; st.notifyChange()
                    }
                })
            }
            parts.append(flxVList(spacing: 6, opts))
        } else {
            parts.append(flxHList(spacing: 8, [
                AnyView(TextField(viewModel.formatIcebergValue(spec.defaultValue, spec: spec), text: editBinding)
                    .font(flxFont(13, .regular, .monospaced))
                    .foregroundColor(p.textPrimary))
                    .flxPlainTextField().flxPad(.horizontal, 10).flxFrame(height: 32)
                    .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 7, lineWidth: 0.5),
                CraftPrimaryButton(title: localeStore.ui("iceberg.val.save"), height: 32, horizontalPadding: 14, fontSize: 12, palette: p) {
                    commitInlineEdit(spec: spec)
                }
            ]))
        }
        return flxVList(alignment: .leading, spacing: 12, parts).flxPad(16)
    }

    private func aiFallbackRow(query: String, p: FlxCraftPalette) -> AnyView {
        var block: [AnyView] = [
            _flxPlainBtn(
                flxHList(spacing: 8, [
                    flxIcon("sparkles", 13, .medium, p.textSecondary).flxFrame(width: 18),
                    flxText(localeStore.ui("iceberg.cmdk.ask_ai", params: ["query": query]), 12.5, .medium, p.textPrimary).flxLineLimit(1),
                    flxSpacer(),
                    flxText("⌘↩", 10.5, .medium, p.textSecondary, .monospaced)
                        .flxPad(.horizontal, 6).flxFrame(height: 20)
                        .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
                ]).flxPad(.horizontal, 10).flxFrame(height: 44)
                    .craftBg(hoveredId == "__ask_ai" ? p.rowHoverFill : .clear, radius: 8).flxShapeRR(8)
            ) { viewModel.triggerPaletteAskAi() }
            .flxHover { hoveredId = $0 ? "__ask_ai" : (hoveredId == "__ask_ai" ? nil : hoveredId) }
        ]
        if let note = st.paletteAiNotice, !note.isEmpty {
            var noticeRow: [AnyView] = [flxText(note, 11.5, .regular, p.textSecondary), flxSpacer()]
            if viewModel.brainState.config.isColdStart {
                noticeRow.append(CraftBorderedButton(title: localeStore.ui("iceberg.cmdk.go_brain"), height: 24, horizontalPadding: 9, palette: p) {
                    viewModel.closeCommandPalette(); viewModel.openSettings(section: .aiModels)
                })
            }
            block.append(flxHList(spacing: 8, noticeRow).flxPad(.horizontal, 12).flxPad(.vertical, 6))
        }
        return flxVList(alignment: .leading, spacing: 2, block)
    }

    private func footerBar(_ p: FlxCraftPalette) -> AnyView {
        flxHList(spacing: 8, [
            flxText(localeStore.ui("iceberg.cmdk.footer_hint"), 11, .regular, p.textTertiary),
            flxSpacer()
        ]).flxPad(.horizontal, 16).flxFrame(height: 34)
    }

    private func activateSetting(_ spec: IcebergCapabilitySpec) {
        if spec.valueType == .bool {
            let cur = viewModel.icebergEffectiveValue(for: spec.key).boolValue ?? false
            flxTask { await viewModel.requestIcebergSet(key: spec.key, value: .bool(!cur), reason: "command palette toggle") }
        } else {
            let cur = viewModel.icebergEffectiveValue(for: spec.key)
            st.paletteEditBuffer = cur.stringValue ?? (cur.uint64Value.map(String.init) ?? "")
            st.paletteExpandedKey = spec.key
            st.notifyChange()
        }
    }

    private func commitInlineEdit(spec: IcebergCapabilitySpec) {
        let raw = st.paletteEditBuffer.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        let val: JSONValue
        switch spec.valueType {
        case .int:
            guard let n = Int64(raw) else { return }
            val = .int(n)
        case .float:
            guard let d = Double(raw) else { return }
            val = .double(d)
        default:
            val = .string(raw)
        }
        flxTask {
            await viewModel.requestIcebergSet(key: spec.key, value: val, reason: "command palette edit")
            st.paletteExpandedKey = nil; st.notifyChange()
        }
    }

    private func handleSubmit() {
        let entries = viewModel.filteredIcebergPaletteEntries(query: st.paletteQuery)
        if let first = entries.first {
            switch first.kind {
            case .setting(let spec): activateSetting(spec)
            case .quickAction(let id, _, _, _): viewModel.runIcebergQuickAction(id)
            }
        } else {
            viewModel.triggerPaletteAskAi()
        }
    }

    private func iconForDomain(_ domain: String) -> String {
        switch domain {
        case "general": return "slider.horizontal.3"
        case "routing": return "arrow.triangle.branch"
        case "inbound": return "network"
        case "capture": return "shield"
        case "safety", "privacy": return "lock.shield"
        case "dns": return "globe"
        case "heal": return "waveform.path.ecg"
        default: return "gearshape"
        }
    }
}
