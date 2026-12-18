// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 62 Live Connections & Roaming Recovery orchestration on `AppViewModel`:
/// - Visibility-gated, power-friendly 2s polling (immediately cancelled when sheet hides or window resigns active)
/// - Fail-closed `conn.list` / `conn.close` / `conn.close_all` / `conn.stats` / `network.roam` / `network.roam_status`
@MainActor
public extension AppViewModel {
    var filteredLiveConnections: [LiveConnRecord] {
        LiveConnFormatter.filterRecords(liveConnState.connections, query: liveConnState.searchQuery)
    }

    func openLiveConnectionsSheet(confirmCloseAll: Bool = false) {
        let st = liveConnState
        st.isSheetPresented = true
        st.isConfirmingCloseAll = confirmCloseAll
        if confirmCloseAll { st.stateFilter = .active }
        st.notifyChange()
        if connectionPhase == .connected && st.isWindowActive {
            startLiveConnPolling()
        }
        scheduleLiveConnRefresh()
    }

    private func scheduleLiveConnRefresh() {
        let st = liveConnState
        st.liveConnRefreshGeneration &+= 1
        let scheduledGen = st.liveConnRefreshGeneration
        st.refreshTask?.cancel()
        st.refreshTask = Task { [weak self] in
            guard let self, !Task.isCancelled else { return }
            guard self.liveConnState.liveConnRefreshGeneration == scheduledGen else { return }
            _ = await self.performLiveConnRefresh(silent: false, expectedGeneration: scheduledGen)
        }
    }

    func closeLiveConnectionsSheet() {
        let st = liveConnState
        st.liveConnRefreshGeneration &+= 1
        st.waterfallRefreshGeneration &+= 1
        st.refreshTask?.cancel()
        st.refreshTask = nil
        st.waterfallTask?.cancel()
        st.waterfallTask = nil
        st.isSheetPresented = false
        st.isConfirmingCloseAll = false
        st.isLoading = false
        st.isLoadingWaterfall = false
        stopLiveConnPolling()
        st.notifyChange()
    }

    func setLiveConnWindowActive(_ active: Bool) {
        let st = liveConnState
        guard st.isWindowActive != active else { return }
        st.isWindowActive = active
        if active && st.isSheetPresented && connectionPhase == .connected {
            startLiveConnPolling()
        } else if !active {
            stopLiveConnPolling()
        }
        st.notifyChange()
    }

    func setLiveConnStateFilter(_ filter: LiveConnStateFilter) {
        let st = liveConnState
        guard st.stateFilter != filter else { return }
        st.stateFilter = filter
        if filter != .active { st.isConfirmingCloseAll = false }
        st.notifyChange()
        scheduleLiveConnRefresh()
    }

    func setLiveConnSearchQuery(_ query: String) {
        liveConnState.searchQuery = query
        liveConnState.notifyChange()
    }

    /// Start gentle 2-second polling ONLY while the Live Connections view is visible, window is active, and daemon is connected.
    func startLiveConnPolling(intervalNanoseconds: UInt64 = 2_000_000_000) {
        stopLiveConnPolling()
        guard liveConnState.isSheetPresented, liveConnState.isWindowActive, connectionPhase == .connected else {
            return
        }
        liveConnState.pollTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: intervalNanoseconds)
                guard !Task.isCancelled, let self else { break }
                guard self.liveConnState.isSheetPresented,
                      self.liveConnState.isWindowActive,
                      self.connectionPhase == .connected else {
                    self.stopLiveConnPolling()
                    break
                }
                await self.refreshLiveConnectionsSnapshot(silent: true)
            }
        }
    }

    func stopLiveConnPolling() {
        liveConnState.pollTask?.cancel()
        liveConnState.pollTask = nil
    }

    func clearLiveConnBanner() {
        liveConnState.bannerClearTask?.cancel()
        liveConnState.bannerClearTask = nil
        liveConnState.statusBanner = nil
        liveConnState.isStatusBannerError = false
        liveConnState.notifyChange()
    }

    internal func setLiveConnBanner(_ message: String, isError: Bool) {
        let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if isError && trimmed.caseInsensitiveCompare("ok") == .orderedSame { return }
        let st = liveConnState
        st.bannerClearTask?.cancel()
        st.statusBanner = trimmed
        st.isStatusBannerError = isError
        st.notifyChange()
        guard !isError else { return }
        st.bannerClearTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 4_000_000_000)
            guard !Task.isCancelled, let self, self.liveConnState.statusBanner == trimmed else { return }
            self.clearLiveConnBanner()
        }
    }

    /// Fetch `conn.list`, `conn.stats`, and `network.roam_status` with strict fail-closed decoding.
    @discardableResult
    func refreshLiveConnectionsSnapshot(silent: Bool = false) async -> Bool {
        await performLiveConnRefresh(silent: silent, expectedGeneration: nil)
    }

    private func performLiveConnRefresh(silent: Bool, expectedGeneration: UInt64?) async -> Bool {
        let st = liveConnState
        let generation: UInt64
        if let expected = expectedGeneration {
            guard expected == st.liveConnRefreshGeneration && !Task.isCancelled else {
                return false
            }
            generation = expected
        } else {
            st.refreshTask?.cancel()
            st.refreshTask = nil
            st.liveConnRefreshGeneration &+= 1
            generation = st.liveConnRefreshGeneration
        }
        let requestedFilter = st.stateFilter
        if !silent {
            st.isLoading = true
            st.notifyChange()
        }
        defer {
            if generation == st.liveConnRefreshGeneration && st.isLoading {
                st.isLoading = false
                st.notifyChange()
            }
        }

        let loc = localeStore.requestedLocale
        let listEnv = await transport.connList(state: requestedFilter, limit: 200, locale: loc)
        guard generation == st.liveConnRefreshGeneration && !Task.isCancelled else {
            return false
        }
        lastEnvelope = listEnv

        if listEnv.code == .daemonUnreachable {
            handleDaemonUnreachable(listEnv)
            stopLiveConnPolling()
            if !silent {
                setLiveConnBanner(localeStore.renderEnvelopeMessage(listEnv), isError: true)
            }
            return false
        }

        guard listEnv.ok, let page = listEnv.facts.decode(LiveConnListPage.self) else {
            if !listEnv.ok {
                setLiveConnBanner(localeStore.renderEnvelopeMessage(listEnv), isError: true)
            } else if !silent {
                setLiveConnBanner(localeStore.ui("err.internal"), isError: true)
            }
            return false
        }

        st.connections = page.connections
        st.activeCount = page.activeCount
        st.closedHistoryCount = page.closedHistoryCount
        if page.activeCount == 0 { st.isConfirmingCloseAll = false }

        let statsEnv = await transport.connStats(locale: loc)
        guard generation == st.liveConnRefreshGeneration && !Task.isCancelled else {
            return false
        }
        if statsEnv.ok, let decodedStats = statsEnv.facts.decode(LiveConnStatsSnapshot.self) {
            st.stats = decodedStats
            st.activeCount = decodedStats.activeCount
            st.closedHistoryCount = decodedStats.closedHistoryCount
        }

        let roamEnv = await transport.networkRoamStatus(locale: loc)
        guard generation == st.liveConnRefreshGeneration && !Task.isCancelled else {
            return false
        }
        if roamEnv.ok, let decodedRoam = roamEnv.facts.decode(NetworkRoamStatusSnapshot.self) {
            st.roamStatus = decodedRoam
        }

        // Wave 83B: Optional on-demand L1 tunnel observability (gracefully degrades on older daemons).
        let obsEnv = await transport.l1Observability(locale: loc)
        guard generation == st.liveConnRefreshGeneration && !Task.isCancelled else {
            return false
        }
        if obsEnv.ok, let decodedObs = L1ObservabilitySnapshot.decode(from: obsEnv.facts) {
            st.l1Observability = decodedObs
        } else {
            st.l1Observability = nil
        }

        // Wave 84C: Refresh capture waterfall on demand when Waterfall segment is active.
        if st.activeTab == .waterfall {
            _ = await refreshCaptureWaterfall(silent: true)
            guard generation == st.liveConnRefreshGeneration && !Task.isCancelled else {
                return false
            }
        }

        if st.isStatusBannerError { clearLiveConnBanner() } else { st.notifyChange() }
        return true
    }

    /// Abort a single active connection by ID via `conn.close`.
    @discardableResult
    func closeLiveConnection(id rawId: String, hostDisplay: String? = nil) async -> Bool {
        let id = rawId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty, !liveConnState.closingConnIds.contains(id) else { return false }
        let st = liveConnState
        st.closingConnIds.insert(id)
        st.notifyChange()
        defer {
            st.closingConnIds.remove(id)
            st.notifyChange()
        }

        let env = await transport.connClose(id: id, reason: "macos ui close", locale: localeStore.requestedLocale)
        lastEnvelope = env
        guard env.ok, let result = env.facts.decode(LiveConnCloseResult.self) else {
            let msg = env.ok ? localeStore.ui("err.internal") : localeStore.renderEnvelopeMessage(env)
            setLiveConnBanner(msg, isError: true)
            return false
        }

        st.liveConnRefreshGeneration &+= 1
        if result.closed && st.stateFilter == .active {
            st.connections.removeAll { $0.id == id }
            st.activeCount = max(0, st.activeCount - 1)
        }
        let targetHost = hostDisplay ?? id
        setLiveConnBanner(localeStore.ui("liveconn.closed_one_done", params: ["host": targetHost]), isError: false)
        await refreshLiveConnectionsSnapshot(silent: true)
        return result.closed
    }

    /// Bulk-close matching active connections via `conn.close_all`.
    @discardableResult
    func closeAllLiveConnections(
        outbound: String? = nil,
        circleId: String? = nil,
        ruleType: String? = nil
    ) async -> Int? {
        let st = liveConnState
        guard !st.isClosingAll else { return nil }
        st.isConfirmingCloseAll = false
        st.isClosingAll = true
        st.notifyChange()
        defer {
            st.isClosingAll = false
            st.notifyChange()
        }

        let env = await transport.connCloseAll(
            outbound: outbound,
            circleId: circleId,
            ruleType: ruleType,
            reason: "macos ui close all",
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        guard env.ok, let result = env.facts.decode(LiveConnCloseAllResult.self) else {
            let msg = env.ok ? localeStore.ui("err.internal") : localeStore.renderEnvelopeMessage(env)
            setLiveConnBanner(msg, isError: true)
            if !st.isSheetPresented { showToast(msg, tone: .error, logToRuntime: true) }
            return nil
        }

        st.liveConnRefreshGeneration &+= 1
        st.activeCount = result.remainingActive
        let summary = result.closedCount > 0
            ? localeStore.ui("liveconn.closed_all_done", params: ["count": "\(result.closedCount)"])
            : localeStore.ui("liveconn.closed_all_none")
        setLiveConnBanner(summary, isError: false)
        if !st.isSheetPresented { showToast(summary, tone: .success, logToRuntime: true) }
        await refreshLiveConnectionsSnapshot(silent: true)
        return result.closedCount
    }

    /// Trigger manual roaming recovery via `network.roam` (`reason = "manual"`).
    @discardableResult
    func triggerManualRoam(
        circleId: String? = nil,
        closeStaleConns: Bool = true
    ) async -> NetworkRoamReport? {
        let st = liveConnState
        guard !st.isRoaming else { return nil }
        st.isRoaming = true
        st.notifyChange()
        defer {
            st.isRoaming = false
            st.notifyChange()
        }

        let env = await transport.networkRoam(
            reason: .manual,
            circleId: circleId,
            closeStaleConns: closeStaleConns,
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        guard env.ok, let report = env.facts.decode(NetworkRoamReport.self) else {
            let msg = env.ok ? localeStore.ui("err.internal") : localeStore.renderEnvelopeMessage(env)
            setLiveConnBanner(msg, isError: true)
            if !st.isSheetPresented { showToast(msg, tone: .error, logToRuntime: true) }
            return nil
        }

        st.liveConnRefreshGeneration &+= 1
        st.lastRoamReport = report
        let summary = report.closedConns > 0
            ? localeStore.ui("liveconn.roam_done", params: ["count": "\(report.closedConns)"])
            : localeStore.ui("liveconn.roam_done_clean")
        setLiveConnBanner(summary, isError: false)
        if !st.isSheetPresented { showToast(summary, tone: .success, logToRuntime: true) }
        appendRuntimeLog(category: .connection, source: .system, summary: summary)
        if st.isSheetPresented {
            await refreshLiveConnectionsSnapshot(silent: true)
        } else {
            let roamEnv = await transport.networkRoamStatus(locale: localeStore.requestedLocale)
            if roamEnv.ok, let decoded = roamEnv.facts.decode(NetworkRoamStatusSnapshot.self) {
                st.roamStatus = decoded
                st.notifyChange()
            }
        }
        return report
    }
}
