// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 84C on-demand traffic waterfall, 1-click replay, and sanitized HAR export orchestration.
/// Gracefully degrades on older daemons without `capture.waterfall` (single-focus empty state, zero error spam).
@MainActor
public extension AppViewModel {
    var filteredWaterfallEntries: [WaterfallEntry] {
        guard let entries = liveConnState.waterfallSnapshot?.entries else { return [] }
        return CaptureWaterfallFormatter.filterEntries(
            entries,
            query: liveConnState.searchQuery,
            maxCount: CaptureWaterfallSnapshot.maxRenderedEntries
        )
    }

    func setLiveConnActiveTab(_ tab: LiveConnSheetTab) {
        let st = liveConnState
        guard st.activeTab != tab else { return }
        st.activeTab = tab
        if tab != .connections {
            st.isConfirmingCloseAll = false
        }
        st.notifyChange()
        if tab == .waterfall {
            scheduleWaterfallRefresh()
        }
    }

    private func scheduleWaterfallRefresh() {
        let st = liveConnState
        st.waterfallRefreshGeneration &+= 1
        let expectedGen = st.waterfallRefreshGeneration
        st.waterfallTask?.cancel()
        st.waterfallTask = Task { [weak self] in
            guard let self, !Task.isCancelled else { return }
            guard self.liveConnState.waterfallRefreshGeneration == expectedGen else { return }
            _ = await self.performWaterfallRefresh(silent: false, expectedGeneration: expectedGen)
        }
    }

    /// Fetch `capture.waterfall` with strict bounded entry cap and silent degradation on legacy daemons.
    @discardableResult
    func refreshCaptureWaterfall(silent: Bool = false) async -> Bool {
        await performWaterfallRefresh(silent: silent, expectedGeneration: nil)
    }

    @inline(never)
    private func beginWaterfallGen(silent: Bool, expectedGeneration: UInt64?) -> UInt64? {
        let st = liveConnState
        let generation: UInt64
        if let expected = expectedGeneration {
            guard expected == st.waterfallRefreshGeneration && !Task.isCancelled else { return nil }
            generation = expected
        } else {
            st.waterfallTask?.cancel(); st.waterfallTask = nil
            st.waterfallRefreshGeneration &+= 1; generation = st.waterfallRefreshGeneration
        }
        if !silent { st.isLoadingWaterfall = true; st.notifyChange() }
        return generation
    }

    @inline(never)
    private func finishWaterfallEnv(_ env: ResponseEnvelope, generation: UInt64) -> Bool {
        let st = liveConnState
        guard generation == st.waterfallRefreshGeneration && !Task.isCancelled else { return false }
        if env.code == .daemonUnreachable { handleDaemonUnreachable(env); stopLiveConnPolling(); return false }
        guard env.ok, let snapshot = CaptureWaterfallSnapshot.decode(from: env.facts, maxEntries: CaptureWaterfallSnapshot.maxRenderedEntries) else {
            st.isWaterfallSupported = false; st.waterfallSnapshot = nil; st.notifyChange(); return false
        }
        st.isWaterfallSupported = true; st.waterfallSnapshot = snapshot; st.notifyChange(); return true
    }

    @inline(never)
    private func checkCaptureActionOk(_ env: ResponseEnvelope) -> Bool {
        lastEnvelope = env
        if env.code == .daemonUnreachable {
            handleDaemonUnreachable(env); stopLiveConnPolling()
            setLiveConnBanner(localeStore.renderEnvelopeMessage(env), isError: true); return false
        }
        guard env.ok else {
            let msg = env.code == .notFound ? localeStore.ui(_Uk.waterfall_unsupported_action) : localeStore.renderEnvelopeMessage(env)
            setLiveConnBanner(msg, isError: env.code != .notFound); return false
        }
        return true
    }

    @inline(never)
    private func applyReplayEnv(_ env: ResponseEnvelope, entry: WaterfallEntry) -> CaptureReplayResult? {
        guard checkCaptureActionOk(env) else { return nil }
        let result = CaptureReplayResult.decode(from: env.facts, fallbackSourceId: entry.id)
        let statusText = result.statusCode.map { "\($0)" } ?? "—"
        let banner = (result.durationMs ?? 0) > 0
            ? localeStore.ui(_Uk.waterfall_replay_done, params: ["host": entry.host, "status": statusText, "duration": "\(result.durationMs ?? 0) ms"])
            : localeStore.ui(_Uk.waterfall_replay_done_no_duration, "host", entry.host, "status", statusText)
        setLiveConnBanner(banner, isError: false)
        return result
    }

    @inline(never)
    private func applyHarEnv(_ env: ResponseEnvelope) -> CaptureHarExportResult? {
        guard checkCaptureActionOk(env) else { return nil }
        guard let result = CaptureHarExportResult.decode(from: env.facts), !result.harJson.isEmpty else {
            setLiveConnBanner(localeStore.ui(_Uk.waterfall_export_har_empty), isError: false); return nil
        }
        liveConnState.lastExportedHar = result; liveConnState.notifyChange(); return result
    }

    private func performWaterfallRefresh(silent: Bool, expectedGeneration: UInt64?) async -> Bool {
        guard let generation = beginWaterfallGen(silent: silent, expectedGeneration: expectedGeneration) else { return false }
        defer {
            let st = liveConnState
            if generation == st.waterfallRefreshGeneration && st.isLoadingWaterfall { st.isLoadingWaterfall = false; st.notifyChange() }
        }
        let env = await transport.captureWaterfall(query: nil, limit: Wave84CaptureRpcParams.defaultLimit, locale: localeStore.requestedLocale)
        return finishWaterfallEnv(env, generation: generation)
    }

    /// Replay a single captured non-bypassed request via `capture.replay`.
    /// Fail-closed: sensitive privacy-bypassed entries are never replayed.
    @discardableResult
    func replayCapturedRequest(_ entry: WaterfallEntry) async -> CaptureReplayResult? {
        let st = liveConnState
        guard entry.canReplay else { setLiveConnBanner(localeStore.ui(_Uk.waterfall_replay_bypassed_blocked), isError: false); return nil }
        guard !st.replayingEntryIds.contains(entry.id) else { return nil }
        st.replayingEntryIds.insert(entry.id); st.notifyChange()
        defer { st.replayingEntryIds.remove(entry.id); st.notifyChange() }
        let env = await transport.captureReplay(id: entry.id, reason: "macos ui replay", locale: localeStore.requestedLocale)
        guard let result = applyReplayEnv(env, entry: entry) else { return nil }
        _ = await refreshCaptureWaterfall(silent: true)
        return result
    }

    /// Request a fail-closed sanitized HAR export via `capture.export_har` with client-side defense-in-depth redaction.
    @discardableResult
    func exportSanitizedHar() async -> CaptureHarExportResult? {
        let st = liveConnState
        guard !st.isExportingHar else { return nil }
        st.isExportingHar = true; st.notifyChange()
        defer { st.isExportingHar = false; st.notifyChange() }
        let env = await transport.captureExportHar(query: st.searchQuery, limit: Wave84CaptureRpcParams.defaultLimit, locale: localeStore.requestedLocale)
        return applyHarEnv(env)
    }

    func reportHarExportSaved(entryCount: Int) {
        setLiveConnBanner(
            localeStore.ui(_Uk.waterfall_export_har_done, params: ["count": "\(max(0, entryCount))"]),
            isError: false
        )
    }

    func reportHarExportCopied(entryCount: Int) {
        setLiveConnBanner(
            localeStore.ui(_Uk.waterfall_copy_har_done, params: ["count": "\(max(0, entryCount))"]),
            isError: false
        )
    }
}
