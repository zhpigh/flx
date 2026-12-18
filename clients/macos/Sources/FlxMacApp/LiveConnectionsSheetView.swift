// SPDX-License-Identifier: Apache-2.0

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
            stack.append(filterToolbar(p))
            stack.append(listContainer(p))
        }

        return flxVList(alignment: .leading, spacing: 12, stack)
            .flxPad(.top, 36).flxPad(.horizontal, 24).flxPad(.bottom, 20)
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
            localeStore.ui("liveconn.mode_connections"),
            localeStore.ui("liveconn.mode_waterfall")
        ]
        return flxHList(alignment: .center, spacing: 8, [
            CraftStatusDot(color: dotColor, size: 7),
            flxText(localeStore.ui("liveconn.title"), 17.5, .semibold, p.textPrimary).flxTrack(-0.3),
            flxNumericText("\(st.activeCount)", 11.5, .medium, p.textSecondary)
                .flxPad(.horizontal, 7).flxFrame(height: 20)
                .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
                .ltrTechnicalField(),
            flxSpacer(8),
            flxSegmented(labels: modeLabels, selected: modeSelected, palette: p, compact: true) { idx in
                viewModel.setLiveConnActiveTab(modeTabs[idx])
            },
            CraftBorderedButton(
                title: localeStore.ui("liveconn.close_sheet"),
                height: 28, horizontalPadding: 12, palette: p
            ) { viewModel.closeLiveConnectionsSheet() }
                .keyboardShortcut(.escape, modifiers: []).flxAny()
        ])
    }

    private func summaryCard(_ p: FlxCraftPalette) -> AnyView {
        let upBytes = st.stats?.totalUploadBytes ?? st.connections.reduce(0) { $0 &+ $1.uploadBytes }
        let downBytes = st.stats?.totalDownloadBytes ?? st.connections.reduce(0) { $0 &+ $1.downloadBytes }
        let trafficText = "↑ \(LiveConnFormatter.formatBytes(upBytes))  ↓ \(LiveConnFormatter.formatBytes(downBytes))"
        let roamText = formattedRoamSummary()
        return flxHList(alignment: .center, spacing: 14, [
            metricBlock(label: localeStore.ui("liveconn.metric_active"), value: "\(st.activeCount)", mono: true, p: p),
            Rectangle().fill(p.hairline).flxFrame(width: 0.5, height: 28),
            metricBlock(label: localeStore.ui("liveconn.metric_traffic"), value: trafficText, mono: true, p: p),
            Rectangle().fill(p.hairline).flxFrame(width: 0.5, height: 28),
            metricBlock(label: localeStore.ui("liveconn.metric_roam"), value: roamText, mono: false, p: p),
            flxSpacer(8),
            CraftBorderedButton(
                title: localeStore.ui(st.isRoaming ? "liveconn.action_roaming" : "liveconn.action_roam"),
                systemImage: "arrow.triangle.2.circlepath",
                height: 28, horizontalPadding: 10, palette: p,
                disabled: st.isRoaming || isOffline
            ) { flxTask { _ = await viewModel.triggerManualRoam() } },
            CraftBorderedButton(
                title: localeStore.ui(st.isClosingAll ? "liveconn.action_closing_all" : "liveconn.action_close_all"),
                systemImage: "xmark.circle", destructive: true,
                height: 28, horizontalPadding: 10, palette: p,
                disabled: st.activeCount == 0 || st.isClosingAll || isOffline
            ) { st.isConfirmingCloseAll.toggle(); st.notifyChange() }
        ])
        .flxPad(flxEdge(16, 12))
        .craftElevatedCard(palette: p, cornerRadius: 12)
    }

    private func metricBlock(label: String, value: String, mono: Bool, p: FlxCraftPalette) -> AnyView {
        let valueView = (mono ? flxNumericText(value, 12.5, .semibold, p.textPrimary) : flxText(value, 12.5, .semibold, p.textPrimary))
            .flxLineLimit(1)
        return flxVList(alignment: .leading, spacing: 2, [
            flxText(label, 10.5, .regular, p.textTertiary).flxLineLimit(1),
            mono ? valueView.ltrTechnicalField() : valueView
        ])
    }

    private func formattedRoamSummary() -> String {
        if st.isRoaming || st.roamStatus?.inFlight == true {
            return localeStore.ui("liveconn.roam_in_flight")
        }
        guard let roam = st.roamStatus, roam.roamCount > 0, let ts = roam.lastRoamAtMs else {
            return localeStore.ui("liveconn.roam_ready")
        }
        let timeStr = LiveConnFormatter.formatClockTime(epochMs: ts)
        switch roam.lastReason {
        case .wake:
            return localeStore.ui("liveconn.roam_last_wake", params: ["time": timeStr])
        case .interfaceChange:
            return localeStore.ui("liveconn.roam_last_switch", params: ["time": timeStr])
        case .manual, .none:
            return localeStore.ui("liveconn.roam_last_manual", params: ["time": timeStr])
        }
    }

    // MARK: - Inline Confirmation & Feedback

    private func confirmCloseAllCard(_ p: FlxCraftPalette) -> AnyView {
        flxHList(alignment: .center, spacing: 10, [
            CraftStatusDot(color: p.statusAmber, size: 7),
            flxText(
                localeStore.ui("liveconn.confirm_close_all_desc", params: ["count": "\(st.activeCount)"]),
                12, .medium, p.textPrimary
            ).flxFixed(horizontal: false, vertical: true),
            flxSpacer(8),
            CraftBorderedButton(
                title: localeStore.ui("iceberg.confirm.cancel"),
                height: 26, horizontalPadding: 10, palette: p
            ) {
                st.isConfirmingCloseAll = false
                st.notifyChange()
            },
            CraftPrimaryButton(
                title: localeStore.ui("liveconn.confirm_close_all_btn"),
                height: 26, horizontalPadding: 11, fontSize: 12, palette: p,
                disabled: st.isClosingAll
            ) { flxTask { _ = await viewModel.closeAllLiveConnections() } }
        ])
        .flxPad(flxEdge(14, 10))
        .craftBoxSurface(fill: p.cardSurface, border: p.statusAmber.opacity(0.45), radius: 10, lineWidth: 0.75)
    }

    private func inlineBanner(_ text: String, isError: Bool, p: FlxCraftPalette) -> AnyView {
        flxHList(spacing: 8, [
            CraftStatusDot(color: isError ? p.statusRed : p.statusGreen, size: 6),
            flxText(text, 12, .medium, isError ? p.statusRed : p.textPrimary).flxLineLimit(2),
            flxSpacer(4),
            _flxPlainBtn(flxIcon("xmark", 10, .medium, p.textTertiary).flxFrame(width: 20, height: 20)) {
                viewModel.clearLiveConnBanner()
            }
        ])
        .flxPad(flxEdge(12, 8))
        .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 8, lineWidth: 0.5)
    }

    // MARK: - Filter Toolbar

    private func filterToolbar(_ p: FlxCraftPalette) -> AnyView {
        let tabs: [LiveConnStateFilter] = [.active, .closed]
        let selectedIdx = st.stateFilter == .closed ? 1 : 0
        let labels = [
            "\(localeStore.ui("liveconn.tab_active")) (\(st.activeCount))",
            "\(localeStore.ui("liveconn.tab_history")) (\(st.closedHistoryCount))"
        ]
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

        return flxHList(spacing: 10, [
            flxSegmented(labels: labels, selected: selectedIdx, palette: p) { idx in
                viewModel.setLiveConnStateFilter(tabs[idx])
            },
            flxSpacer(8),
            flxHList(spacing: 6, searchItems)
                .flxPad(.horizontal, 10).flxFrame(width: 210, height: 28)
                .craftBoxSurface(fill: p.inputFill, border: p.hairline, radius: 7, lineWidth: 0.5)
        ])
    }

    // MARK: - Connection List & Rows

    private func listContainer(_ p: FlxCraftPalette) -> AnyView {
        if isOffline {
            return LiveConnEmptyStateCard(symbol: "wifi.slash", titleKey: "liveconn.offline_title", hintKey: "liveconn.offline_hint", palette: p, localeStore: localeStore)
        }
        let items = viewModel.filteredLiveConnections
        if items.isEmpty {
            let hasSearch = !st.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            let titleKey = hasSearch
                ? "liveconn.empty_search_title"
                : (st.stateFilter == .closed ? "liveconn.empty_history_title" : "liveconn.empty_active_title")
            let hintKey = hasSearch
                ? "liveconn.empty_search_hint"
                : (st.stateFilter == .closed ? "liveconn.empty_history_hint" : "liveconn.empty_active_hint")
            return LiveConnEmptyStateCard(symbol: "arrow.left.arrow.right", titleKey: titleKey, hintKey: hintKey, palette: p, localeStore: localeStore)
        }

        var rows: [AnyView] = []
        for (idx, conn) in items.enumerated() {
            if idx > 0 { rows.append(flxDivider(p.hairline)) }
            rows.append(connectionRow(conn, p: p))
        }
        let scrollableCard = flxScroll(.vertical, indicators: true, flxLazyVList(spacing: 0, rows).flxPad(flxEdge(12, 4)))
            .flxClip()
            .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
            .craftElevatedCard(palette: p, cornerRadius: 12)
        if items.count > 24 {
            return scrollableCard
        }
        let naturalCard = flxVList(spacing: 0, rows)
            .flxPad(flxEdge(12, 4))
            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
            .craftElevatedCard(palette: p, cornerRadius: 12)
        return AnyView(
            ViewThatFits(in: .vertical) {
                naturalCard
                scrollableCard
            }
        )
    }

    private func connectionRow(_ conn: LiveConnRecord, p: FlxCraftPalette) -> AnyView {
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

        var topLine: [AnyView] = [
            CraftStatusDot(color: conn.state == .active ? p.statusGreen : p.textTertiary, size: 5.5),
            flxText(hostText, 12.5, .medium, p.textPrimary)
                .flxLineLimit(1, trunc: .middle)
                .flxHelp(hostText)
                .ltrTechnicalField(),
            CraftProtocolBadge(label: conn.protocolBadge, palette: p),
            flxSpacer(8),
            flxNumericText(
                "↑ \(LiveConnFormatter.formatBytes(conn.uploadBytes))  ↓ \(LiveConnFormatter.formatBytes(conn.downloadBytes))  ·  \(LiveConnFormatter.formatDuration(conn.durationMs))",
                11, .regular, p.textSecondary
            ).flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField()
        ]

        if conn.state == .active {
            topLine.append(
                _flxPlainBtn(
                    flxIcon(isClosing ? "hourglass" : "xmark", 10, .semibold, isHovered ? p.statusRed : p.textSecondary)
                        .flxFrame(width: 24, height: 24)
                        .craftBoxSurface(
                            fill: isHovered ? p.rowSelectedFill : p.badgeFill,
                            border: p.badgeBorder, radius: 6, lineWidth: 0.5
                        )
                ) { flxTask { _ = await viewModel.closeLiveConnection(id: conn.id, hostDisplay: hostText) } }
                    .flxDisabled(isClosing)
                    .flxHelp(localeStore.ui("liveconn.close_one"))
            )
        }

        var metaItems: [AnyView] = [
            flxText(ruleText, 11, .regular, p.textSecondary).flxLineLimit(1, trunc: .tail),
            flxIcon("arrow.right", 9, .medium, p.textTertiary),
            flxText(routeLabel, 11, .medium, p.textPrimary).flxLineLimit(1, trunc: .tail)
        ]
        if let cid = conn.circleId, !cid.isEmpty {
            metaItems.append(
                flxText(localeStore.ui("liveconn.circle_badge", params: ["name": cid]), 10, .medium, p.textSecondary)
                    .flxPad(.horizontal, 6).flxFrame(height: 17)
                    .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
            )
        }
        metaItems.append(flxSpacer(4))
        metaItems.append(LiveConnQuickRuleMenuButton(
            targetHostPort: hostText, isRowHovered: isHovered,
            viewModel: viewModel, palette: p, localeStore: localeStore
        ))

        return flxVList(alignment: .leading, spacing: 4, [
            flxHList(alignment: .center, spacing: 8, topLine),
            flxHList(alignment: .center, spacing: 6, metaItems).flxPad(.leading, 13.5)
        ])
        .flxPad(flxEdge(6, 9)).craftBg(isHovered ? p.rowHoverFill : .clear, radius: 7)
        .flxHover { hovering in hoveredConnId = hovering ? conn.id : (hoveredConnId == conn.id ? nil : hoveredConnId) }
    }

    private func localizedOutbound(_ raw: String) -> String {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "direct": return localeStore.ui("mode.direct")
        case "reject": return localeStore.ui("rules.target.reject")
        default: return raw
        }
    }

    private func localizedRuleDisplay(for conn: LiveConnRecord) -> String {
        let rtRaw = conn.ruleType.trimmingCharacters(in: .whitespacesAndNewlines)
        let rpRaw = conn.rulePayload.trimmingCharacters(in: .whitespacesAndNewlines)
        let rtLower = rtRaw.lowercased()
        let typeLabel: String
        switch rtLower {
        case "service_pack": typeLabel = localeStore.ui("liveconn.rule_type.service_pack")
        case "default", "final": typeLabel = localeStore.ui("liveconn.rule_type.default")
        case "rule", "user_rule": typeLabel = localeStore.ui("liveconn.rule_type.rule")
        case "domain", "domain_suffix", "domain-suffix", "domain_keyword", "domain-keyword":
            typeLabel = localeStore.ui("liveconn.rule_type.domain")
        case "ip_cidr", "ip-cidr", "geoip": typeLabel = localeStore.ui("liveconn.rule_type.ip")
        case "process", "app_process", "process_and_target": typeLabel = localeStore.ui("liveconn.rule_type.app")
        case "node_policy": typeLabel = localeStore.ui("rules.layer.node_policy")
        default: typeLabel = rtRaw
        }
        if rpRaw.isEmpty {
            return (rtLower == "final" || rtLower == "default") ? localeStore.ui("liveconn.rule_default") : typeLabel
        }
        let payloadLabel: String
        switch rpRaw.lowercased() {
        case "direct", "china_direct": payloadLabel = localeStore.ui("mode.direct")
        case "reject": payloadLabel = localeStore.ui("rules.target.reject")
        case "global": payloadLabel = localeStore.ui("mode.global")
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
