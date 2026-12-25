// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Single-line compact Strategy B filter capsules (`All / Slow / Blocked / Proxy / Direct`)
/// paired with grouping switch (`Flat / App / Process / Domain`).
/// Zero redundant borders, zero duplicate refresh icon, tabular sans-serif counts only.
@MainActor @inline(never)
func LiveConnTimelineFilterBar(
    counts: LiveConnTimelineCounts,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let st = viewModel.liveConnState
    let filterItems: [AnyView] = LiveConnTimelineFilter.allCases.map { flt in
        let selected = st.timelineFilter == flt
        let title = _timelineFilterLabel(flt, localeStore: localeStore)
        let cnt = counts.count(for: flt)
        let fg: Color = selected ? p.chipActiveText : p.textSecondary
        let bg: Color = selected ? p.chipActiveFill : p.chipInactiveFill
        let border: Color = selected ? .clear : p.hairline
        var parts: [AnyView] = [
            flxText(title, 11, selected ? .semibold : .medium, fg).flxLineLimit(1).flxNoWrap()
        ]
        if cnt > 0 {
            parts.append(flxNumericText("\(cnt)", 10.5, .medium, fg.opacity(selected ? 0.85 : 0.78)).ltrTechnicalField())
        }
        return _flxPlainBtn(
            flxHL(4, parts)
                .flxPadH(9).flxFrame(height: 24)
                .craftCapsuleSurface(fill: bg, border: border, lineWidth: 0.5)
        ) { viewModel.setLiveConnTimelineFilter(flt) }
    }

    let groups: [LiveConnTimelineGroupBy] = [.none, .app, .process, .domain]
    let groupLabels = [
        localeStore.ui(_Uk.liveconn_tl_group_none),
        localeStore.ui(_Uk.liveconn_tl_group_app),
        localeStore.ui(_Uk.liveconn_tl_group_process),
        localeStore.ui(_Uk.liveconn_tl_group_domain)
    ]
    let selectedGroupIdx = groups.firstIndex(of: st.timelineGroupBy) ?? 0

    return flxH3(
        8,
        flxHL(5, filterItems),
        flxSpacer(8),
        flxSegmented(labels: groupLabels, selected: selectedGroupIdx, palette: p, compact: true) { idx in
            viewModel.setLiveConnTimelineGroupBy(groups[idx])
        }
    )
}

/// Compact monochrome group header rendered when `groupBy != .none`.
@MainActor @inline(never)
func LiveConnTimelineGroupHeader(
    group: LiveConnTimelineGroup,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    var items: [AnyView] = [
        p.t(group.key, _fs(23, 2, 21, 1)).ltrTechnicalField(),
        p.n("\(group.count)", _fs(20, 1, 22))
            .flxPadH(6).flxFrame(height: 17)
            .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
            .ltrTechnicalField()
    ]
    if group.slowCount > 0 {
        items.append(
            flxH2(4, CraftStatusDot(color: p.statusAmber, size: 5), flxNumericText("\(localeStore.ui(_Uk.liveconn_tl_filter_slow)) \(group.slowCount)", 10.5, .medium, p.textSecondary))
                .flxPadH(6).flxFrame(height: 17)
                .flxBox(p, 17, 18, 5)
        )
    }
    if group.blockedCount > 0 {
        items.append(
            flxH2(4, CraftStatusDot(color: p.statusRed, size: 5), flxNumericText("\(localeStore.ui(_Uk.liveconn_tl_filter_blocked)) \(group.blockedCount)", 10.5, .medium, p.textSecondary))
                .flxPadH(6).flxFrame(height: 17)
                .flxBox(p, 17, 18, 5)
        )
    }
    items.append(flxSpacer(4))
    return flxHL(6, items).flxPad(6, 7)
}

/// Restrained monochrome "Diagnose" pill button placed on each connection row.
@MainActor @inline(never)
func LiveConnDiagnoseActionButton(
    connId: String,
    host: String,
    processName: String?,
    isRowHovered: Bool,
    isActive: Bool,
    isLoading: Bool,
    isOffline: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let fg: Color = (isActive || isRowHovered) ? p.textPrimary : p.textSecondary
    let fill: Color = isActive ? p.rowSelectedFill : (isRowHovered ? p.rowSelectedFill : p.badgeFill)
    return _flxPlainTask(
        flxH2(
            3,
            flxIcon(isLoading ? "hourglass" : "stethoscope", 9.5, .medium, fg),
            flxText(localeStore.ui(_Uk.liveconn_diag_action), 10.5, .medium, fg).flxLineLimit(1)
        )
        .flxPadH(7).flxFrame(height: 20)
        .craftBoxSurface(fill: fill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
    ) {
        _ = await viewModel.diagnoseLiveConnection(id: connId, host: host, processName: processName)
    }
    .flxDisabled(isOffline || isLoading)
    .flxOpacity((isActive || isRowHovered) ? 1.0 : 0.78)
    .flxHelp(localeStore.ui(_Uk.liveconn_diag_action))
}

/// Compact inline loading strip while `conn.diagnose` is in flight.
@MainActor @inline(never)
func LiveConnDiagnosisLoadingStrip(
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    flxH3(
        8,
        p.ic("hourglass", _fs(22, 0, 23)),
        p.u(localeStore, _Uk.liveconn_diag_loading, _fs(22, 1, 22)),
        flxSpacer(4)
    )
    .flxPad(12, 9)
    .flxBox(p, 4, 5, 10)
    .flxPad(.leading, 14).flxPad(.bottom, 6)
}

/// Pure monochrome inline diagnosis card displaying real stage timings (zero fake `0 ms`),
/// matched rule/outbound, human verdict, and single primary button "Apply Rule Now" (`conn.quick_rule`).
@MainActor @inline(never)
func LiveConnDiagnosisCard(
    report: LiveConnDiagnosisReport,
    isOffline: Bool,
    viewModel: AppViewModel,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let st = viewModel.liveConnState
    let dotColor = _verdictDotColor(report.verdict, palette: p)
    let verdictText = _verdictTitle(report.verdict, localeStore: localeStore)

    let header = flxH4(
        8,
        CraftStatusDot(color: dotColor, size: 6.5),
        p.t(verdictText, _fs(24, 2, 21, 1)),
        flxSpacer(6),
        _flxPlainBtn(p.ic("xmark", _fs(20, 1, 23)).flxFrame(width: 20, height: 20)) {
            viewModel.dismissLiveConnDiagnosis()
        }
    )

    var sections: [AnyView] = [header]
    if !report.reason.isEmpty {
        sections.append(p.t(report.reason, _fs(22, 0, 22, 2)).flxLineLimit(2))
    }

    let stageCells: [AnyView] = [
        _stageCell(localeStore.ui(_Uk.waterfall_phase_dns), report.dnsMs, p: p),
        _stageCell(localeStore.ui(_Uk.waterfall_phase_connect), report.connectMs, p: p),
        _stageCell(localeStore.ui(_Uk.waterfall_phase_tls), report.tlsMs, p: p),
        _stageCell(localeStore.ui(_Uk.waterfall_phase_ttfb), report.ttfbMs, p: p),
        _stageCell(localeStore.ui(_Uk.liveconn_diag_stage_latency), report.latencyMs, p: p)
    ]
    sections.append(flxHL(8, stageCells))

    var metaItems: [AnyView] = [
        p.u(localeStore, _Uk.liveconn_diag_matched_rule, _fs(21, 0, 23)),
        p.t(report.matchedRule ?? "—", _fs(21, 1, 22)).flxLineLimit(1, trunc: .middle).ltrTechnicalField(),
        p.t("·", _fs(21, 0, 23)),
        p.u(localeStore, _Uk.liveconn_diag_current_exit, _fs(21, 0, 23)),
        p.t(_localizedDiagOutbound(report.currentOutbound, localeStore: localeStore), _fs(21, 1, 21)).flxLineLimit(1)
    ]
    if let proc = report.processName, !proc.isEmpty {
        metaItems.append(p.t("·", _fs(21, 0, 23)))
        metaItems.append(p.t(proc, _fs(21, 0, 22)).flxLineLimit(1).ltrTechnicalField())
    }
    metaItems.append(flxSpacer(4))
    sections.append(flxHL(5, metaItems))

    if let suggestion = report.effectiveQuickRule {
        let preview = _quickRulePreview(suggestion, localeStore: localeStore)
        let btnKey = st.isApplyingQuickRule ? _Uk.liveconn_diag_applying_rule : _Uk.liveconn_diag_apply_rule_btn
        let actionRow = flxH3(
            10,
            p.t(preview, _fs(22, 1, 22)).flxLineLimit(1, trunc: .middle).ltrTechnicalField(),
            flxSpacer(8),
            p.upbt(
                localeStore,
                btnKey,
                "bolt.fill",
                _bf(26, 12, 23, false, st.isApplyingQuickRule || isOffline)
            ) { _ = await viewModel.applyLiveConnQuickRule(suggestion) }
        )
        sections.append(p.div())
        sections.append(actionRow)
    }

    return flxVL(8, sections)
        .flxPad(12, 10)
        .flxBox(p, 4, 5, 10)
        .flxPad(.leading, 14).flxPad(.bottom, 6)
}

@inline(never)
private func _stageCell(_ label: String, _ ms: UInt64?, p: FlxCraftPalette) -> AnyView {
    let val = LiveConnLatencyText.format(ms)
    let isMeasured = LiveConnLatencyText.sanitize(ms) != nil
    return flxV2(
        2,
        p.t(label, _fs(19, 0, 23, 1)),
        flxNumericText(val, 11.5, isMeasured ? .semibold : .regular, isMeasured ? p.textPrimary : p.textTertiary)
            .flxLineLimit(1)
            .ltrTechnicalField()
    )
    .flxPad(8, 5)
    .flxBox(p, 3, 6, 7)
}

@MainActor
private func _timelineFilterLabel(_ filter: LiveConnTimelineFilter, localeStore: GlobalLocaleStore) -> String {
    switch filter {
    case .all: return localeStore.ui(_Uk.liveconn_tl_filter_all)
    case .slow: return localeStore.ui(_Uk.liveconn_tl_filter_slow)
    case .blocked: return localeStore.ui(_Uk.liveconn_tl_filter_blocked)
    case .proxy: return localeStore.ui(_Uk.liveconn_tl_filter_proxy)
    case .direct: return localeStore.ui(_Uk.liveconn_tl_filter_direct)
    }
}

private func _verdictDotColor(_ verdict: LiveConnDiagnosisVerdict, palette p: FlxCraftPalette) -> Color {
    switch verdict {
    case .ok: return p.statusGreen
    case .slowExit, .dnsSplitMismatch: return p.statusAmber
    case .blocked, .timeoutOrRst: return p.statusRed
    }
}

@MainActor
private func _verdictTitle(_ verdict: LiveConnDiagnosisVerdict, localeStore: GlobalLocaleStore) -> String {
    switch verdict {
    case .ok: return localeStore.ui(_Uk.liveconn_diag_verdict_ok)
    case .slowExit: return localeStore.ui(_Uk.liveconn_diag_verdict_slow_exit)
    case .blocked: return localeStore.ui(_Uk.liveconn_diag_verdict_blocked)
    case .dnsSplitMismatch: return localeStore.ui(_Uk.liveconn_diag_verdict_dns_split_mismatch)
    case .timeoutOrRst: return localeStore.ui(_Uk.liveconn_diag_verdict_timeout_or_rst)
    }
}

@MainActor
private func _localizedDiagOutbound(_ raw: String, localeStore: GlobalLocaleStore) -> String {
    switch _flxTrimLow(raw) {
    case "direct": return localeStore.ui(_Uk.mode_direct)
    case "reject", "block": return localeStore.ui(_Uk.rules_target_reject)
    case "proxy": return localeStore.ui(_Uk.liveconn_tl_filter_proxy)
    default: return raw.isEmpty ? "—" : raw
    }
}

@MainActor
private func _quickRulePreview(_ rule: LiveConnQuickRuleSuggestion, localeStore: GlobalLocaleStore) -> String {
    let kind: String
    switch rule.matchKind {
    case .domain: kind = localeStore.ui(_Uk.liveconn_diag_kind_domain)
    case .process: kind = localeStore.ui(_Uk.liveconn_diag_kind_process)
    case .app: kind = localeStore.ui(_Uk.liveconn_diag_kind_app)
    }
    let target: String
    switch rule.action {
    case .direct: target = localeStore.ui(_Uk.mode_direct)
    case .proxy: target = rule.outbound ?? localeStore.ui(_Uk.liveconn_tl_filter_proxy)
    case .block: target = localeStore.ui(_Uk.rules_target_reject)
    case .exit: target = rule.outbound ?? localeStore.ui(_Uk.liveconn_tl_filter_proxy)
    }
    return "\(kind) \(rule.pattern) → \(target)"
}
#endif
