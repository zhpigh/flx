// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import AppKit
import FlxClientCore
import SwiftUI

/// Wave 62 Live Connections & Roaming Recovery sheet (`conn.*` + `network.roam*`).
/// Follows `lux-ui-design` Strategy B monochrome tokens, progressive disclosure,
/// visibility-gated 2s polling (zero background spin), and zero system alerts.
struct LiveConnectionsSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var hoveredConnId: String? = nil

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var st: Wave62LiveConnState { viewModel.liveConnState }
    private var isOffline: Bool { viewModel.connectionPhase == .offline }

    private var searchBinding: Binding<String> {
        Binding(
            get: { viewModel.liveConnState.searchQuery },
            set: { viewModel.setLiveConnSearchQuery($0) }
        )
    }

    var body: AnyView {
        let p = palette
        let layoutDir: LayoutDirection = localeStore.direction == .rtl ? .rightToLeft : .leftToRight
        var stack: [AnyView] = [headerRow(p), summaryCard(p)]
        if let tunnelStrip = LiveConnTunnelSummaryStrip(snapshot: st.l1Observability, palette: p, localeStore: localeStore) {
            stack.append(tunnelStrip)
        }
        if st.isConfirmingCloseAll {
            stack.append(confirmCloseAllCard(p))
        }
        if let banner = st.statusBanner?.trimmingCharacters(in: .whitespacesAndNewlines),
           !banner.isEmpty,
           !(st.isStatusBannerError && banner.caseInsensitiveCompare("ok") == .orderedSame) {
            stack.append(inlineBanner(banner, isError: st.isStatusBannerError, p: p))
        }
        if st.activeTab == .waterfall {
            stack.append(LiveConnWaterfallToolbar(viewModel: viewModel, localeStore: localeStore, palette: p, searchBinding: searchBinding, isOffline: isOffline))
            stack.append(LiveConnWaterfallListSection(viewModel: viewModel, localeStore: localeStore, palette: p, isOffline: isOffline))
        } else {
            let timeline = viewModel.effectiveLiveConnTimeline
            stack.append(filterToolbar(p))
            stack.append(LiveConnTimelineFilterBar(counts: timeline.counts, viewModel: viewModel, palette: p, localeStore: localeStore))
            stack.append(listContainer(timeline, p: p))
        }

        return flxVL(12, stack)
            .flxPad(.top, 36).flxPadH(24).flxPad(.bottom, 20)
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .flxFillBg(p.stage)
            .environment(\.layoutDirection, layoutDir)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
            .tint(p.accent)
            .onAppear {
                viewModel.setLiveConnWindowActive(NSApp?.isActive ?? true)
                viewModel.startLiveConnPolling()
                flxTask { await viewModel.refreshLiveConnectionsSnapshot(silent: true) }
            }
            .onDisappear { viewModel.stopLiveConnPolling() }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in
                viewModel.setLiveConnWindowActive(false)
            }
            .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
                viewModel.setLiveConnWindowActive(true)
            }
            .onChange(of: viewModel.connectionPhase) { _, phase in
                if phase == .connected { viewModel.startLiveConnPolling() } else { viewModel.stopLiveConnPolling() }
            }
            .flxAny()
    }

    // MARK: - Header & Top Compact Summary Strip

    private func headerRow(_ p: FlxCraftPalette) -> AnyView {
        let dotColor = isOffline ? p.statusRed : (viewModel.connectionPhase == .connected ? p.statusGreen : p.statusAmber)
        let modeTabs: [LiveConnSheetTab] = [.connections, .waterfall]
        let modeSelected = st.activeTab == .waterfall ? 1 : 0
        let modeLabels = [
            localeStore.ui(_Uk.liveconn_mode_connections),
            localeStore.ui(_Uk.liveconn_mode_waterfall)
        ]
        return flxHL(8, [
            CraftStatusDot(color: dotColor, size: 7),
            p.u(localeStore, _Uk.liveconn_title, _fs(35, 2, 21)).flxTrack(-0.3),
            p.n("\(st.activeCount)", _fs(23, 1, 22))
                .flxPadH(7).flxFrame(height: 20)
                .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
                .ltrTechnicalField(),
            flxSpacer(8),
            flxSegmented(labels: modeLabels, selected: modeSelected, palette: p, compact: true) { idx in
                viewModel.setLiveConnActiveTab(modeTabs[idx])
            },
            p.ub(localeStore, _Uk.liveconn_close_sheet) { viewModel.closeLiveConnectionsSheet() }
                .keyboardShortcut(.escape, modifiers: []).flxAny()
        ])
    }

    private func summaryCard(_ p: FlxCraftPalette) -> AnyView {
        let upBytes = st.stats?.totalUploadBytes ?? st.connections.reduce(0) { $0 &+ $1.uploadBytes }
        let downBytes = st.stats?.totalDownloadBytes ?? st.connections.reduce(0) { $0 &+ $1.downloadBytes }
        let trafficText = "↑ \(LiveConnFormatter.formatBytes(upBytes))  ↓ \(LiveConnFormatter.formatBytes(downBytes))"
        let roamText = formattedRoamSummary()
        return flxHL(14, [
            metricBlock(label: localeStore.ui(_Uk.liveconn_metric_active), value: "\(st.activeCount)", mono: true, p: p),
            Rectangle().fill(p.hairline).flxFrame(width: 0.5, height: 28),
            metricBlock(label: localeStore.ui(_Uk.liveconn_metric_traffic), value: trafficText, mono: true, p: p),
            Rectangle().fill(p.hairline).flxFrame(width: 0.5, height: 28),
            metricBlock(label: localeStore.ui(_Uk.liveconn_metric_roam), value: roamText, mono: false, p: p),
            flxSpacer(8),
            p.bt(localeStore.ui(st.isRoaming ? "liveconn.action_roaming" : "liveconn.action_roam"), "arrow.triangle.2.circlepath", _bf(28, 10, 24, false, st.isRoaming || isOffline)) { _ = await viewModel.triggerManualRoam() },
            p.b(localeStore.ui(st.isClosingAll ? "liveconn.action_closing_all" : "liveconn.action_close_all"), "xmark.circle", _bf(28, 10, 24, true, st.activeCount == 0 || st.isClosingAll || isOffline)) { st.isConfirmingCloseAll.toggle(); st.notifyChange() }
        ])
        .flxPad(16, 12)
        .flxCard(p)
    }

    private func metricBlock(label: String, value: String, mono: Bool, p: FlxCraftPalette) -> AnyView {
        let valueView = (mono ? p.n(value, _fs(25, 2, 21)) : p.t(value, _fs(25, 2, 21)))
            .flxLineLimit(1)
        return flxV2(2, p.t(label, _fs(21, 0, 23, 1)), mono ? valueView.ltrTechnicalField() : valueView)
    }

    private func formattedRoamSummary() -> String {
        if st.isRoaming || st.roamStatus?.inFlight == true {
            return localeStore.ui(_Uk.liveconn_roam_in_flight)
        }
        guard let roam = st.roamStatus, roam.roamCount > 0, let ts = roam.lastRoamAtMs else {
            return localeStore.ui(_Uk.liveconn_roam_ready)
        }
        let timeStr = LiveConnFormatter.formatClockTime(epochMs: ts)
        switch roam.lastReason {
        case .wake:
            return localeStore.ui(_Uk.liveconn_roam_last_wake, "time", timeStr)
        case .interfaceChange:
            return localeStore.ui(_Uk.liveconn_roam_last_switch, "time", timeStr)
        case .manual, .none:
            return localeStore.ui(_Uk.liveconn_roam_last_manual, "time", timeStr)
        }
    }

    // MARK: - Inline Confirmation & Feedback

    private func confirmCloseAllCard(_ p: FlxCraftPalette) -> AnyView {
        flxH5(10, p.dot(29, 7), p.t(localeStore.ui(_Uk.liveconn_confirm_close_all_desc, "count", "\(st.activeCount)"), _fs(24, 1, 21, 2)), flxSpacer(8), p.ub(localeStore, _Uk.iceberg_confirm_cancel, nil, _bf(26, 10, 24, false, false)) {
                st.isConfirmingCloseAll = false
                st.notifyChange()
            }, p.upbt(localeStore, _Uk.liveconn_confirm_close_all_btn, nil, _bf(26, 11, 24, false, st.isClosingAll)) { _ = await viewModel.closeAllLiveConnections() })
        .flxPad(14, 10)
        .craftBoxSurface(fill: p.cardSurface, border: p.statusAmber.opacity(0.45), radius: 10, lineWidth: 0.5)
    }

    private func inlineBanner(_ text: String, isError: Bool, p: FlxCraftPalette) -> AnyView {
        flxH4(8, CraftStatusDot(color: isError ? p.statusRed : p.statusGreen), flxText(text, 12, .medium, isError ? p.statusRed : p.textPrimary).flxLineLimit(2), flxSpacer(4), _flxPlainBtn(p.ic("xmark", _fs(20, 1, 23)).flxFrame(width: 20, height: 20)) {
                viewModel.clearLiveConnBanner()
            })
        .flxPad(12, 8)
        .flxBox(p, 9, 6, 8)
    }

    // MARK: - Filter Toolbar

    private func filterToolbar(_ p: FlxCraftPalette) -> AnyView {
        let tabs: [LiveConnStateFilter] = [.active, .closed]
        let selectedIdx = st.stateFilter == .closed ? 1 : 0
        let labels = [
            "\(localeStore.ui(_Uk.liveconn_tab_active)) (\(st.activeCount))",
            "\(localeStore.ui(_Uk.liveconn_tab_history)) (\(st.closedHistoryCount))"
        ]
        var searchItems: [AnyView] = [
            p.ic("magnifyingglass", _fs(23, 0, 23)),
            flxTextField(localeStore.ui(_Uk.liveconn_search_placeholder), text: searchBinding, color: p.textPrimary)
        ]
        if !st.searchQuery.isEmpty {
            searchItems.append(_flxPlainBtn(
                p.ic("xmark.circle.fill", _fs(22, 0, 23))
            ) { viewModel.setLiveConnSearchQuery("") })
        }

        return flxH3(10, flxSegmented(labels: labels, selected: selectedIdx, palette: p) { idx in
                viewModel.setLiveConnStateFilter(tabs[idx])
            }, flxSpacer(8), flxHL(6, searchItems)
                .flxPadH(10).flxFrame(width: 210, height: 28)
                .flxBox(p, 9, 6, 7))
    }

    // MARK: - Connection List & Rows

    private func listContainer(_ timeline: LiveConnTimelineSnapshot, p: FlxCraftPalette) -> AnyView {
        if isOffline {
            return LiveConnEmptyStateCard(symbol: "wifi.slash", titleKey: "liveconn.offline_title", hintKey: "liveconn.offline_hint", palette: p, localeStore: localeStore)
        }
        let totalItems = timeline.groups.reduce(0) { $0 + $1.connections.count }
        if totalItems == 0 {
            let hasFilter = !_flxTrim(st.searchQuery).isEmpty || st.timelineFilter != .all
            let titleKey = hasFilter
                ? "liveconn.empty_search_title"
                : (st.stateFilter == .closed ? "liveconn.empty_history_title" : "liveconn.empty_active_title")
            let hintKey = hasFilter
                ? "liveconn.empty_search_hint"
                : (st.stateFilter == .closed ? "liveconn.empty_history_hint" : "liveconn.empty_active_hint")
            return LiveConnEmptyStateCard(symbol: "arrow.left.arrow.right", titleKey: titleKey, hintKey: hintKey, palette: p, localeStore: localeStore)
        }

        let recordMap = Dictionary(st.connections.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let showGroupHeaders = timeline.groupBy != .none
        var rows: [AnyView] = []
        for (gIdx, grp) in timeline.groups.enumerated() {
            if showGroupHeaders {
                if gIdx > 0 { rows.append(p.div()) }
                rows.append(LiveConnTimelineGroupHeader(group: grp, palette: p, localeStore: localeStore))
            }
            for (idx, item) in grp.connections.enumerated() {
                if idx > 0 || (!showGroupHeaders && gIdx > 0) { rows.append(p.div()) }
                let conn = recordMap[item.id] ?? LiveConnRecord(
                    id: item.id, network: "tcp", host: item.host, port: 0,
                    ruleType: "default", rulePayload: "", outbound: item.outbound,
                    state: _flxLow(item.status) == "closed" ? .closed : .active,
                    uploadBytes: item.upBytes, downloadBytes: item.downBytes,
                    processName: item.processName, appName: item.appName
                )
                rows.append(connectionRow(conn, timelineItem: item, p: p))
                if st.diagnosedConnId == item.id {
                    if let report = st.activeDiagnosis {
                        rows.append(LiveConnDiagnosisCard(report: report, isOffline: isOffline, viewModel: viewModel, palette: p, localeStore: localeStore))
                    } else if st.diagnosingConnId == item.id {
                        rows.append(LiveConnDiagnosisLoadingStrip(palette: p, localeStore: localeStore))
                    }
                }
            }
        }
        let scrollableCard = flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 0, rows).flxPad(12, 4))
            .flxClip()
            .flxFill()
            .flxCard(p)
        if totalItems > 24 {
            return scrollableCard
        }
        let naturalCard = flxVC(0, rows)
            .flxPad(12, 4)
            .flxFillWLead()
            .flxCard(p)
        return AnyView(
            ViewThatFits(in: .vertical) {
                naturalCard
                scrollableCard
            }
        )
    }

    private func connectionRow(_ conn: LiveConnRecord, timelineItem: LiveConnTimelineItem?, p: FlxCraftPalette) -> AnyView {
        let isHovered = hoveredConnId == conn.id
        let isClosing = st.closingConnIds.contains(conn.id)
        let hostText = conn.sanitizedHostPort
        let outboundLabel = localizedOutbound(conn.outbound)
        let routeLabel: String = {
            if let grp = conn.group, !grp.isEmpty, grp != conn.outbound {
                return "\(grp) / \(outboundLabel)"
            }
            return outboundLabel
        }()
        let ruleText = localizedRuleDisplay(for: conn)
        let procName = timelineItem?.processName ?? conn.processName
        let appOrProc = timelineItem?.appName ?? procName ?? conn.appName

        var topLine: [AnyView] = [
            CraftStatusDot(color: conn.state == .active ? p.statusGreen : p.textTertiary, size: 5.5),
            p.t(hostText, _fs(25, 1, 21))
                .flxLineLimit(1, trunc: .middle)
                .flxHelp(hostText)
                .ltrTechnicalField(),
            CraftProtocolBadge(label: conn.protocolBadge, palette: p)
        ]
        if let ms = timelineItem?.primaryLatencyMs, ms > 0 {
            topLine.append(
                p.n("\(ms) ms", _fs(21, 1, 22))
                    .flxPadH(6).flxFrame(height: 18)
                    .flxBox(p, 17, 18, 5)
                    .ltrTechnicalField()
            )
        }
        topLine.append(flxSpacer(8))
        topLine.append(
            p.n("↑ \(LiveConnFormatter.formatBytes(conn.uploadBytes))  ↓ \(LiveConnFormatter.formatBytes(conn.downloadBytes))  ·  \(LiveConnFormatter.formatDuration(conn.durationMs))", _fs(22, 0, 22, 13))
        )

        if conn.state == .active {
            topLine.append(
                _flxPlainTask(
                    flxIcon(isClosing ? "hourglass" : "xmark", 10, .semibold, isHovered ? p.statusRed : p.textSecondary)
                        .flxFrame(width: 24, height: 24)
                        .craftBoxSurface(
                            fill: isHovered ? p.rowSelectedFill : p.badgeFill,
                            border: p.badgeBorder, radius: 6, lineWidth: 0.5
                        )
                ) { _ = await viewModel.closeLiveConnection(id: conn.id, hostDisplay: hostText) }
                    .flxDisabled(isClosing)
                    .flxHelp(localeStore.ui(_Uk.liveconn_close_one))
            )
        }

        var metaItems: [AnyView] = [
            p.t(ruleText, _fs(22, 0, 22)).flxLineLimit(1, trunc: .tail),
            p.ic("arrow.right", _fs(18, 1, 23)),
            p.t(routeLabel, _fs(22, 1, 21)).flxLineLimit(1, trunc: .tail)
        ]
        if let appOrProc, !appOrProc.isEmpty, st.timelineGroupBy == .none {
            metaItems.append(
                p.t(appOrProc, _fs(20, 1, 22))
                    .flxPadH(6).flxFrame(height: 17)
                    .flxBox(p, 17, 18, 5)
                    .ltrTechnicalField()
            )
        }
        if let cid = conn.circleId, !cid.isEmpty {
            metaItems.append(
                p.t(localeStore.ui(_Uk.liveconn_circle_badge, "name", cid), _fs(20, 1, 22))
                    .flxPadH(6).flxFrame(height: 17)
                    .flxBox(p, 17, 18, 5)
            )
        }
        metaItems.append(flxSpacer(4))
        if st.isDiagnoseSupported {
            metaItems.append(LiveConnDiagnoseActionButton(
                connId: conn.id, host: hostText, processName: procName,
                isRowHovered: isHovered, isActive: st.diagnosedConnId == conn.id,
                isLoading: st.diagnosingConnId == conn.id, isOffline: isOffline,
                viewModel: viewModel, palette: p, localeStore: localeStore
            ))
        }
        metaItems.append(LiveConnQuickRuleMenuButton(
            targetHostPort: hostText, isRowHovered: isHovered,
            viewModel: viewModel, palette: p, localeStore: localeStore
        ))

        return flxV2(4, flxHL(8, topLine), flxHL(6, metaItems).flxPad(.leading, 13.5))
        .flxPad(6, 9).craftBg(isHovered ? p.rowHoverFill : .clear, radius: 7)
        .flxHover { hovering in hoveredConnId = hovering ? conn.id : (hoveredConnId == conn.id ? nil : hoveredConnId) }
    }

    private func localizedOutbound(_ raw: String) -> String {
        switch _flxTrimLow(raw) {
        case "direct": return localeStore.ui(_Uk.mode_direct)
        case "reject": return localeStore.ui(_Uk.rules_target_reject)
        default: return raw
        }
    }

    private func localizedRuleDisplay(for conn: LiveConnRecord) -> String {
        let rtRaw = _flxTrim(conn.ruleType)
        let rpRaw = _flxTrim(conn.rulePayload)
        let rtLower = _flxLow(rtRaw)
        let typeLabel: String
        switch rtLower {
        case "service_pack": typeLabel = localeStore.ui("liveconn.rule_type.service_pack")
        case "default", "final": typeLabel = localeStore.ui("liveconn.rule_type.default")
        case "rule", "user_rule": typeLabel = localeStore.ui("liveconn.rule_type.rule")
        case "domain", "domain_suffix", "domain-suffix", "domain_keyword", "domain-keyword":
            typeLabel = localeStore.ui(_Uk.liveconn_rule_type_domain)
        case "ip_cidr", "ip-cidr", "geoip": typeLabel = localeStore.ui(_Uk.liveconn_rule_type_ip)
        case "process", "app_process", "process_and_target": typeLabel = localeStore.ui(_Uk.liveconn_rule_type_app)
        case "node_policy": typeLabel = localeStore.ui(_Uk.rules_layer_node_policy)
        default: typeLabel = rtRaw
        }
        if rpRaw.isEmpty {
            return (rtLower == "final" || rtLower == "default") ? localeStore.ui(_Uk.liveconn_rule_default) : typeLabel
        }
        let payloadLabel: String
        switch _flxLow(rpRaw) {
        case "direct", "china_direct": payloadLabel = localeStore.ui(_Uk.mode_direct)
        case "reject": payloadLabel = localeStore.ui(_Uk.rules_target_reject)
        case "global": payloadLabel = localeStore.ui(_Uk.mode_global)
        case "dns": payloadLabel = "DNS"
        case "github": payloadLabel = "GitHub"
        case "gemini": payloadLabel = "Gemini"
        case "openai": payloadLabel = "OpenAI"
        case "claude": payloadLabel = "Claude"
        case "youtube": payloadLabel = "YouTube"
        case "google": payloadLabel = "Google"
        case "telegram": payloadLabel = "Telegram"
        case "discord": payloadLabel = "Discord"
        default: payloadLabel = rpRaw
        }
        return "\(typeLabel) · \(payloadLabel)"
    }
}
#endif
