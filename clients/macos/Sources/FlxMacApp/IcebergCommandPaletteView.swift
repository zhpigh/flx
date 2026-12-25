// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Unified `⌘K` dual-mode command palette (`sovereign.dual-iceberg.v1` §3).
/// Mounted strictly inside `MainControlWindow` via SwiftUI `.commands` (zero `addGlobalMonitor` / `CGEventTap`).
@MainActor @inline(never)
func IcebergCommandPaletteView(
    viewModel: AppViewModel,
    localeStore: GlobalLocaleStore,
    palette: FlxCraftPalette
) -> AnyView {
    let st = viewModel.icebergState
    let p = palette
    let queryBinding = Binding<String>(
        get: { st.paletteQuery },
        set: { next in
            st.paletteQuery = next
            st.paletteSelectedIndex = 0
            st.paletteExpandedKey = nil
            st.paletteAiNotice = nil
            st.notifyChange()
        }
    )
    let editBinding = Binding<String>(
        get: { st.paletteEditBuffer },
        set: { next in st.paletteEditBuffer = next; st.notifyChange() }
    )
    let entries = viewModel.filteredIcebergPaletteEntries(query: st.paletteQuery)
    let visibleEntries: [IcebergPaletteEntry] = {
        let q = _flxTrim(st.paletteQuery)
        if q.isEmpty {
            let recentIds = Set(st.recentPaletteIds)
            let recents = Array(entries.filter { recentIds.contains($0.id) }.prefix(5))
            let suggested = Array(entries.filter { !recentIds.contains($0.id) }.prefix(3))
            return recents + suggested
        }
        return Array(entries.prefix(12))
    }()

    func activateEntry(_ entry: IcebergPaletteEntry) {
        switch entry.kind {
        case .setting(let spec): activateSetting(spec)
        case .quickAction(let id, _, _, _): viewModel.runIcebergQuickAction(id)
        }
    }

    func activateSetting(_ spec: IcebergCapabilitySpec) {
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

    func handleSubmit() {
        guard !visibleEntries.isEmpty else {
            #if !FLX_LEAN_RELEASE
        if viewModel.releaseScope.showsBuiltinAi { viewModel.triggerPaletteAskAi() }
        #endif
            return
        }
        let idx = max(0, min(visibleEntries.count - 1, st.paletteSelectedIndex))
        activateEntry(visibleEntries[idx])
    }

    func moveSelection(_ delta: Int) {
        guard !visibleEntries.isEmpty else { return }
        let count = visibleEntries.count
        let cur = max(0, min(count - 1, st.paletteSelectedIndex))
        st.paletteSelectedIndex = (cur + delta + count) % count
        st.notifyChange()
    }

    let placeholder = viewModel.releaseScope == .v1
        ? V1Copy.t(localeStore, "搜索设置项与操作…")
        : localeStore.ui(_Uk.iceberg_cmdk_placeholder)
    let footerHint = viewModel.releaseScope == .v1
        ? V1Copy.t(localeStore, "回车执行 · 点击设置项可原地修改 · Esc 关闭")
        : localeStore.ui(_Uk.iceberg_cmdk_footer_hint)
    var searchRow: [AnyView] = [
        p.ic("magnifyingglass", _fs(29, 0, 22)),
        flxTextField(placeholder, text: queryBinding, size: 14, color: p.textPrimary, onSubmit: handleSubmit)
            .flxFlexFrame(maxWidth: .infinity)
    ]
    if !st.paletteQuery.isEmpty {
        searchRow.append(_flxPlainBtn(p.ic("xmark.circle.fill", _fs(26, 0, 23)).flxFrame(width: 24, height: 24)) {
            st.paletteQuery = ""; st.paletteAiNotice = nil; st.notifyChange()
        })
    }
    searchRow.append(_flxPlainBtn(
        p.m("Esc", _fs(21, 1, 22)).flxPadH(6).flxFrame(height: 20).flxBox(p, 17, 18, 5)
    ) { viewModel.closeCommandPalette() }.keyboardShortcut(.escape, modifiers: []).flxAny())
    let searchBar = flxHL(10, searchRow).flxPadH(16).flxFrame(height: 48)
    let footerBar = flxH2(8, p.t(footerHint, _fs(22, 0, 23)), flxSpacer()).flxPadH(16).flxFrame(height: 34)

    return _flxIntState(-1) { hst in
        var cardParts: [AnyView] = [searchBar, p.div()]
        if let expandedKey = st.paletteExpandedKey,
           let spec = st.specs.first(where: { $0.key == expandedKey }) {
            cardParts.append(_icebergInlineEditor(spec: spec, editBinding: editBinding, viewModel: viewModel, localeStore: localeStore, p: p))
        } else {
            cardParts.append(_icebergResultsBody(entries: entries, hst: hst, viewModel: viewModel, localeStore: localeStore, p: p, onActivate: activateSetting))
        }
        if let err = st.lastErrorBanner, !err.isEmpty {
            cardParts.append(p.div())
            cardParts.append(flxH3(6, p.dot(29), p.t(err, _fs(23, 0, 29)).flxLineLimit(2), flxSpacer()).flxPad(16, 8))
        }
        cardParts.append(p.div())
        cardParts.append(footerBar)

        let quickKeyButtons: [AnyView] = (1...9).map { num in
            let char = Character(String(num))
            return AnyView(Button("") {
                let idx = num - 1
                if idx < visibleEntries.count { activateEntry(visibleEntries[idx]) }
            }.keyboardShortcut(KeyEquivalent(char), modifiers: [.command]).opacity(0).frame(width: 0, height: 0))
        }
        let arrowKeyButtons: [AnyView] = [
            AnyView(Button("") { moveSelection(-1) }.keyboardShortcut(.upArrow, modifiers: []).opacity(0).frame(width: 0, height: 0)),
            AnyView(Button("") { moveSelection(1) }.keyboardShortcut(.downArrow, modifiers: []).opacity(0).frame(width: 0, height: 0))
        ]
        return AnyView(
            flxGeo { size in
                let panelW = min(580, max(360, size.width - 32))
                let topPad = min(92, max(24, size.height * 0.10))
                let panelMaxH = max(260, size.height - topPad - 20)
                let panel = flxVL(0, cardParts)
                    .flxFrame(width: panelW)
                    .flxFlexFrame(maxHeight: panelMaxH)
                    .craftBoxSurface(fill: p.isDark ? Color(hex: 0x212121) : Color.white, border: p.cardBorder, radius: 16, lineWidth: 0.5)
                    .flxShadow(color: Color.black.opacity(p.isDark ? 0.45 : 0.14), radius: 24, y: 12)
                return flxZList(alignment: .top, [
                    AnyView(Color.black.opacity(p.isDark ? 0.38 : 0.12).flxFill().onTapGesture { viewModel.closeCommandPalette() }),
                    panel.flxPad(.top, topPad).flxPadH(16)
                ] + quickKeyButtons + arrowKeyButtons)
            }
            .onKeyPress(.upArrow) { moveSelection(-1); return .handled }
            .onKeyPress(.downArrow) { moveSelection(1); return .handled }
            .onKeyPress(.escape) { viewModel.closeCommandPalette(); return .handled }
        )
    }
}

@MainActor @inline(never)
private func _icebergResultsBody(
    entries: [IcebergPaletteEntry],
    hst: Binding<Int>,
    viewModel: AppViewModel,
    localeStore: GlobalLocaleStore,
    p: FlxCraftPalette,
    onActivate: @escaping (IcebergCapabilitySpec) -> Void
) -> AnyView {
    let st = viewModel.icebergState
    let q = _flxTrim(st.paletteQuery)
    var rows: [AnyView] = []
    var slot = 0
    func sec(_ key: String) {
        rows.append(p.u(localeStore, key, _fs(22, 1, 23)).flxPadH(8).flxPad(.top, 6).flxPad(.bottom, 2))
    }
    func addRow(_ entry: IcebergPaletteEntry) {
        let idx = slot; slot += 1
        let isHovered = hst.wrappedValue == idx
        let isKbSelected = st.paletteSelectedIndex == idx
        let rowBg: Color = isKbSelected ? p.rowSelectedFill : (isHovered ? p.rowHoverFill : .clear)
        let isApplied = st.appliedIndicatorKey == entry.id
        switch entry.kind {
        case .setting(let spec):
            let currentVal = viewModel.icebergEffectiveValue(for: spec.key)
            let isModified = st.overrides[spec.key] != nil
            var left: [AnyView] = [
                p.ic(_icebergDomainIcon(spec.domain), _fs(27, 0, 22)).flxFrame(width: 18),
                flxV2(1, flxH2(6, p.u(localeStore, spec.labelKey, _fs(26, 1, 21, 1)), isModified ? p.dot(22, 4.5) : AnyView(EmptyView())), p.u(localeStore, spec.descKey, _fs(22, 0, 23, 1))),
                flxSpacer(8)
            ]
            if isApplied {
                left.append(flxH2(4, p.dot(28, 5.5), p.u(localeStore, _Uk.iceberg_status_applied, _fs(22, 1, 22))))
            } else if spec.valueType == .bool {
                left.append(CraftToggleSwitch(isOn: currentVal.boolValue ?? false, activeColor: p.accent, palette: p, compact: true) { next in
                    flxTask { await viewModel.requestIcebergSet(key: spec.key, value: .bool(next), reason: "command palette toggle") }
                })
            } else {
                left.append(p.t(viewModel.formatIcebergValue(currentVal, spec: spec), _fs(24, 1, 22, 1)))
                left.append(p.ic("chevron.right", _fs(20, 1, 23)))
            }
            if isModified {
                left.append(p.ubt(localeStore, _Uk.iceberg_l2_reset_one, nil, _bf(22, 7, 24, false, false)) { await viewModel.requestIcebergReset(key: spec.key) })
            }
            rows.append(_flxPlainBtn(flxHL(8, left).flxPadH(10).flxFrame(height: 44).craftBg(rowBg, radius: 8).flxShapeRR(8)) { onActivate(spec) }
                .flxHover { hst.wrappedValue = $0 ? idx : (hst.wrappedValue == idx ? -1 : hst.wrappedValue) })
        case .quickAction(let actionId, let icon, let titleKey, let subKey):
            let qaIcon: AnyView = (icon == "clock.arrow.circlepath")
                ? flxDesignIcon(.settingsLogs, size: 15, color: p.textSecondary).flxFrame(width: 18)
                : p.ic(icon, _fs(27, 0, 22)).flxFrame(width: 18)
            let row = flxH5(8, qaIcon, p.u(localeStore, titleKey, _fs(26, 1, 21, 1)), p.u(localeStore, subKey, _fs(22, 0, 23, 1)), flxSpacer(), isApplied ? p.u(localeStore, _Uk.iceberg_status_applied, _fs(22, 1, 28)) : p.ic("return", _fs(22, 0, 23))).flxPadH(10).flxFrame(height: 44).craftBg(rowBg, radius: 8).flxShapeRR(8)
            rows.append(_flxPlainBtn(row) { viewModel.runIcebergQuickAction(actionId) }
                .flxHover { hst.wrappedValue = $0 ? idx : (hst.wrappedValue == idx ? -1 : hst.wrappedValue) })
        }
    }
    if q.isEmpty {
        let recentIds = Set(st.recentPaletteIds)
        let recents = entries.filter { recentIds.contains($0.id) }
        let suggested = entries.filter { !recentIds.contains($0.id) }
        if !recents.isEmpty { sec("iceberg.cmdk.recent"); for e in recents.prefix(5) { addRow(e) } }
        if !suggested.isEmpty { sec("iceberg.cmdk.suggested"); for e in suggested.prefix(3) { addRow(e) } }
    } else {
        if !entries.isEmpty { sec("iceberg.cmdk.results"); for e in entries.prefix(12) { addRow(e) } }
        #if !FLX_LEAN_RELEASE
        if viewModel.releaseScope.showsBuiltinAi {
            var block: [AnyView] = [
                _flxPlainBtn(
                    flxH4(8, p.ic("sparkles", _fs(26, 1, 22)).flxFrame(width: 18), p.t(localeStore.ui(_Uk.iceberg_cmdk_ask_ai, "query", q), _fs(25, 1, 21, 1)), flxSpacer(), p.m("⌘↩", _fs(21, 1, 22)).flxPadH(6).flxFrame(height: 20).flxBox(p, 17, 18, 5)).flxPadH(10).flxFrame(height: 44)
                        .craftBg(hst.wrappedValue == -2 ? p.rowHoverFill : .clear, radius: 8).flxShapeRR(8)
                ) { viewModel.triggerPaletteAskAi() }
                .flxHover { hst.wrappedValue = $0 ? -2 : (hst.wrappedValue == -2 ? -1 : hst.wrappedValue) }
            ]
            if let note = st.paletteAiNotice, !note.isEmpty {
                var noticeRow: [AnyView] = [p.t(note, _fs(23, 0, 22)), flxSpacer()]
                if viewModel.brainState.config.isColdStart {
                    noticeRow.append(p.ub(localeStore, _Uk.iceberg_cmdk_go_brain, nil, _bf(24, 9, 24, false, false)) {
                        viewModel.closeCommandPalette(); viewModel.openSettings(section: .aiModels)
                    })
                }
                block.append(flxHL(8, noticeRow).flxPadH(12).flxPad(.vertical, 6))
            }
            rows.append(flxVL(2, block))
        }
        #endif
    }
    return flxScroll(.vertical, indicators: false, flxVL(2, rows).flxPad(10, 8)).flxFlexFrame(maxHeight: 356)
}

@MainActor @inline(never)
private func _icebergInlineEditor(
    spec: IcebergCapabilitySpec, editBinding: Binding<String>, viewModel: AppViewModel, localeStore: GlobalLocaleStore, p: FlxCraftPalette
) -> AnyView {
    let st = viewModel.icebergState
    let cur = viewModel.icebergEffectiveValue(for: spec.key)
    var parts: [AnyView] = [
        flxH5(8, _flxPlainBtn(flxH2(4, p.ic("chevron.left", _fs(22, 1, 22)), p.u(localeStore, _Uk.iceberg_val_back, _fs(24, 1, 22)))) { st.paletteExpandedKey = nil; st.notifyChange() }, flxSpacer(), p.u(localeStore, spec.labelKey, _fs(26, 2, 21)), flxSpacer(), st.overrides[spec.key] != nil
                ? p.ubt(localeStore, _Uk.iceberg_l2_reset_one, nil, _bf(24, 8, 24, false, false)) { await viewModel.requestIcebergReset(key: spec.key); st.paletteExpandedKey = nil; st.notifyChange() }
                : AnyView(EmptyView())),
        p.u(localeStore, spec.descKey, _fs(23, 0, 22, 2))
    ]
    if spec.valueType == .enum && !spec.enumValues.isEmpty {
        let curStr = cur.stringValue ?? ""
        parts.append(flxVC(6, spec.enumValues.map { v in
            let selected = curStr == v
            return _flxPlainTask(
                flxSp2(8, flxText(viewModel.formatIcebergValue(.string(v), spec: spec), 13, selected ? .semibold : .regular, p.textPrimary), selected ? p.ic("checkmark", _fs(22, 2, 21)) : AnyView(EmptyView())).flxPadH(12).flxFrame(height: 36)
                    .craftBoxSurface(fill: selected ? p.rowSelectedFill : p.cardSecondary, border: p.hairline, radius: 8)
            ) {
                await viewModel.requestIcebergSet(key: spec.key, value: .string(v), reason: "command palette enum select")
                st.paletteExpandedKey = nil; st.notifyChange()
            }
        }))
    } else {
        parts.append(flxH2(8, flxTextField(viewModel.formatIcebergValue(spec.defaultValue, spec: spec), text: editBinding, size: 13, design: .monospaced, color: p.textPrimary)
                .flxPadH(10).flxFrame(height: 32).flxBox(p, 9, 5, 7), p.upb(localeStore, _Uk.iceberg_val_save, nil, _bf(32, 14, 24, false, false)) {
                let raw = _flxTrim(st.paletteEditBuffer)
                guard !raw.isEmpty else { return }
                let val: JSONValue
                switch spec.valueType {
                case .int: guard let n = Int64(raw) else { return }; val = .int(n)
                case .float: guard let d = Double(raw) else { return }; val = .double(d)
                default: val = .string(raw)
                }
                flxTask { await viewModel.requestIcebergSet(key: spec.key, value: val, reason: "command palette edit"); st.paletteExpandedKey = nil; st.notifyChange() }
            }))
    }
    return flxVL(12, parts).flxPad(16)
}

private func _icebergDomainIcon(_ domain: String) -> String {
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
