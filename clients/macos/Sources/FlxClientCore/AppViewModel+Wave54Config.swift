// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 54B `sovereign.dual-iceberg.v1` view-model orchestration:
/// `config.*` RPC hydration, bilingual `⌘K` search, R2/R3 merged confirm flow,
/// 15s Dead-Man's Switch countdown, 5s AI Undo Toast, and Activity Log Time Machine.
@MainActor
public extension AppViewModel {
    // MARK: - Hydration (`config.schema`, `config.get`, `config.overrides`, `config.audit`)

    @inline(never)
    private func applyIcebergSchema(_ env: ResponseEnvelope) {
        guard env.ok else { return }
        let st = icebergState
        if let p = env.facts["config_path"]?.stringValue, !p.isEmpty { st.configPath = p }
        if let p = env.facts["audit_path"]?.stringValue, !p.isEmpty { st.auditPath = p }
        if let decoded = env.facts["specs"]?.decode([IcebergCapabilitySpec].self), !decoded.isEmpty { st.specs = decoded }
    }

    @inline(never)
    private func applyIcebergGet(_ env: ResponseEnvelope) {
        guard env.ok else { return }
        let st = icebergState
        if let eff = env.facts["effective"]?.decode([String: JSONValue].self) { st.effective = eff }
        if let pending = env.facts["pending_deadman"]?.decode([IcebergPendingDeadMan].self), let first = pending.first { activateIcebergDeadMan(first) }
        else if st.activeDeadMan != nil { clearIcebergDeadMan() }
    }

    func refreshIcebergConfig() async {
        let loc = localeStore.requestedLocale, st = icebergState
        applyIcebergSchema(await transport.configSchema(locale: loc))
        applyIcebergGet(await transport.configGet(locale: loc))
        let ovEnv = await transport.configOverrides(locale: loc)
        if ovEnv.ok, let decoded = ovEnv.facts["overrides"]?.decode([String: IcebergOverrideMeta].self) { st.overrides = decoded }
        st.reconcileActiveSettingsSection(); st.notifyChange()
    }

    func refreshIcebergAudit() async {
        let st = icebergState
        let actor: IcebergActorKind? = st.auditFilter == .ai ? .ai : (st.auditFilter == .human ? .human : nil)
        let riskMin: IcebergRiskLevel? = st.auditFilter == .highRisk ? .R2 : nil
        let status: IcebergAuditStatus? = st.auditFilter == .failed ? .failed : nil
        let env = await transport.configAudit(
            limit: 100, actorKind: actor, riskMin: riskMin, status: status,
            keyword: _flxTrim(st.auditSearchQuery).isEmpty ? nil : st.auditSearchQuery,
            locale: localeStore.requestedLocale
        )
        if env.ok, let decoded = env.facts["entries"]?.decode([IcebergAuditEntry].self) {
            st.auditEntries = decoded; st.notifyChange()
        }
    }

    // MARK: - Unified `⌘K` Dual-Mode Palette

    func openCommandPalette() {
        let st = icebergState
        st.paletteQuery = ""; st.paletteSelectedIndex = 0; st.paletteExpandedKey = nil
        st.paletteEditBuffer = ""; st.paletteAiNotice = nil; st.isCommandPalettePresented = true
        st.notifyChange()
        _flxRunTask { await self.refreshIcebergConfig() }
    }

    func closeCommandPalette() {
        let st = icebergState
        st.isCommandPalettePresented = false; st.paletteExpandedKey = nil; st.paletteAiNotice = nil
        st.notifyChange()
    }

    func toggleCommandPalette() {
        if icebergState.isCommandPalettePresented { closeCommandPalette() } else { openCommandPalette() }
    }

    func recordRecentPaletteId(_ id: String) {
        var list = icebergState.recentPaletteIds.filter { $0 != id }
        list.insert(id, at: 0)
        icebergState.recentPaletteIds = Array(list.prefix(5))
        icebergState.notifyChange()
    }

    func icebergQuickActions() -> [IcebergPaletteEntry] { IcebergBuiltinSchema.quickActions }

    func filteredIcebergPaletteEntries(query rawQuery: String) -> [IcebergPaletteEntry] {
        IcebergBuiltinSchema.filterPalette(specs: icebergState.specs, recentIds: icebergState.recentPaletteIds, query: rawQuery, localeStore: localeStore)
    }

    func icebergEffectiveValue(for key: String) -> JSONValue {
        if key == "inbound.mixed_port", let livePort = resolvedLiveListenPort {
            return .int(Int64(livePort))
        }
        return icebergState.effective[key] ?? icebergState.specs.first(where: { $0.key == key })?.defaultValue ?? .null
    }

    func formatIcebergValue(_ val: JSONValue, spec: IcebergCapabilitySpec? = nil) -> String {
        IcebergBuiltinSchema.formatValue(val, spec: spec, localeStore: localeStore)
    }

    func runIcebergQuickAction(_ actionId: String) {
        recordRecentPaletteId(actionId)
        switch actionId {
        case "action.cycle_theme":
            let next: ThemePreference = themeController.resolvedTheme == .dark ? .light : .dark
            _flxRunTask { await self.setThemePreference(next) }
            flashIcebergApplied(actionId)
        case "action.sync_prefs_other_apps":
            let synced = syncPrefsToOtherApps(); closeCommandPalette()
            showToast(icebergState.prefsSyncNotice ?? localeStore.ui(_Uk.iceberg_prefs_sync_none), tone: synced.isEmpty ? .info : .success, page: activePage, logToRuntime: false)
        case "action.open_audit":
            closeCommandPalette(); openSettings(section: .activityLog)
        case "action.open_settings":
            closeCommandPalette(); openSettings(section: .general)
        case "action.reset_all":
            closeCommandPalette(); _flxRunTask { await self.requestIcebergResetAll() }
        case "action.open_live_connections":
            closeCommandPalette(); openLiveConnectionsSheet(confirmCloseAll: false)
        case "action.close_all_connections":
            closeCommandPalette(); openLiveConnectionsSheet(confirmCloseAll: true)
        case "action.roam_network":
            closeCommandPalette(); _flxRunTask { _ = await self.triggerManualRoam() }
        default: break
        }
    }

    func triggerPaletteAskAi() {
        guard !_flxTrim(icebergState.paletteQuery).isEmpty else { return }
        icebergState.paletteAiNotice = localeStore.ui(brainState.config.isColdStart ? "iceberg.cmdk.no_model" : "iceberg.cmdk.ai_local_hint")
        icebergState.notifyChange()
    }

    // MARK: - Config Mutations & R2/R3 Confirmation Flow

    func requestIcebergSet(key: String, value: JSONValue, reason: String = "macos ui change", ttlSec: UInt64? = nil) async {
        recordRecentPaletteId(key)
        await executeIcebergAction(.set(ops: [.set(key, value: value)], reason: reason, ttlSec: ttlSec), confirmToken: nil)
    }
    func requestIcebergReset(key: String, reason: String = "macos ui reset") async {
        await executeIcebergAction(.reset(keys: [key], reason: reason), confirmToken: nil)
    }
    func requestIcebergResetAll(reason: String = "macos ui reset all") async {
        await executeIcebergAction(.reset(keys: nil, reason: reason), confirmToken: nil)
    }
    func undoIcebergAuditEntry(_ entry: IcebergAuditEntry) async {
        await executeIcebergAction(.undo(txId: entry.id), confirmToken: nil)
    }
    func restoreIcebergAuditTo(_ entry: IcebergAuditEntry) async {
        await executeIcebergAction(.rollback(txId: entry.id), confirmToken: nil)
    }

    @inline(never)
    private func buildIcebergActionRpc(_ action: IcebergPendingAction, confirmToken: String?) -> (String, [String: JSONValue], String?) {
        var extra: [String: JSONValue] = [:]
        if let tok = confirmToken, !_flxTrim(tok).isEmpty { extra["confirm_token"] = .string(_flxTrim(tok)) }
        switch action {
        case .set(let ops, let reason, let ttlSec):
            extra["ops"] = .array(ops.map(\.jsonValue))
            if let ttlSec { extra["ttl_sec"] = .int(Int64(ttlSec)) }
            return ("config.set", extra, reason)
        case .reset(let keys, let reason):
            if let keys, keys.count == 1, let single = keys.first, !_flxTrim(single).isEmpty {
                extra["key"] = .string(_flxTrim(single))
            } else if let keys, !keys.isEmpty {
                extra["keys"] = .array(keys.map(JSONValue.string))
            }
            return ("config.reset", extra, reason)
        case .undo(let txId):
            extra["tx_id"] = .string(txId)
            return ("config.undo", extra, nil)
        case .rollback(let txId):
            extra["tx_id"] = .string(txId)
            return ("config.rollback", extra, nil)
        }
    }

    @inline(never)
    private func handleIcebergFailure(_ action: IcebergPendingAction, confirmToken: String?, env: ResponseEnvelope) {
        if env.code == .approvalRequired, confirmToken == nil {
            let risk = IcebergRiskLevel(rawValue: env.facts["risk"]?.stringValue ?? "R2") ?? .R2
            let opsHash = env.facts["ops_hash"]?.stringValue ?? ""
            let preview = env.facts["preview"]?.decode(IcebergPreviewBatch.self)
            presentIcebergConfirmModal(IcebergConfirmPrompt(
                opsHash: opsHash, risk: risk, preview: preview,
                reasonText: preview?.humanSummary ?? localeStore.renderEnvelopeMessage(env),
                pendingAction: action, isAiInitiated: false
            ))
            return
        }
        icebergState.lastErrorBanner = localeStore.renderEnvelopeMessage(env)
        icebergState.notifyChange()
    }

    private func executeIcebergAction(_ action: IcebergPendingAction, confirmToken: String?) async {
        let st = icebergState
        st.isMutatingConfig = true; st.lastErrorBanner = nil; st.notifyChange()
        let (method, extra, reason) = buildIcebergActionRpc(action, confirmToken: confirmToken)
        let env = await _flxCallTrusted(transport, method, extra, reason: reason, locale: localeStore.requestedLocale)
        st.isMutatingConfig = false
        if env.ok {
            st.activeConfirmPrompt = nil; st.r3CooldownTask?.cancel(); st.r3CooldownTask = nil
            await refreshIcebergConfig()
            handleIcebergSuccess(action: action, env: env)
            if st.isAuditPanelExpanded || st.activeSettingsSection == .activityLog { await refreshIcebergAudit() }
        } else {
            handleIcebergFailure(action, confirmToken: confirmToken, env: env)
        }
    }

    private func handleIcebergSuccess(action: IcebergPendingAction, env: ResponseEnvelope) {
        if let receipt = env.facts["receipt"]?.decode(IcebergApplyReceipt.self) {
            if let firstKey = receipt.changedKeys.first { flashIcebergApplied(firstKey) }
            if let dm = receipt.deadman { activateIcebergDeadMan(dm) }
            if let toast = receipt.undoToast { activateIcebergUndoToast(toast) }
            if receipt.changedKeys.contains("general.theme"), let themeStr = icebergState.effective["general.theme"]?.stringValue,
               let pref = ThemePreference.fromLegacyRawValue(themeStr) { themeController.setPreference(pref) }
            if receipt.changedKeys.contains("general.language"), let langStr = icebergState.effective["general.language"]?.stringValue {
                localeStore.setPreference(langStr)
            }
        } else if case .set(let ops, _, _) = action, let first = ops.first {
            flashIcebergApplied(first.key)
        } else if case .reset(let keys, _) = action {
            flashIcebergApplied(keys?.first ?? "reset_all")
        }
    }

    func presentIcebergConfirmModal(_ prompt: IcebergConfirmPrompt) {
        let st = icebergState
        st.activeConfirmPrompt = prompt
        st.r3PhraseInput = ""
        st.r3CooldownTask?.cancel()
        st.r3CooldownRemaining = prompt.risk == .R3 ? 3 : 0
        st.notifyChange()
        if prompt.risk == .R3 {
            st.r3CooldownTask = Task { [weak self] in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 1_000_000_000)
                    guard let self, self.icebergState.r3CooldownRemaining > 0 else { break }
                    self.tickR3CooldownSecond()
                }
            }
        }
    }

    func tickR3CooldownSecond() {
        guard icebergState.r3CooldownRemaining > 0 else { return }
        icebergState.r3CooldownRemaining -= 1
        icebergState.notifyChange()
    }

    var canConfirmActiveIcebergModal: Bool {
        guard let prompt = icebergState.activeConfirmPrompt else { return false }
        if icebergState.isMutatingConfig { return false }
        if prompt.risk == .R3 {
            let expected = localeStore.ui(_Uk.iceberg_confirm_r3_word)
            return icebergState.r3CooldownRemaining == 0 && _flxTrim(icebergState.r3PhraseInput).caseInsensitiveCompare(expected) == .orderedSame
        }
        return true
    }

    func confirmIcebergModal() async {
        guard let prompt = icebergState.activeConfirmPrompt, canConfirmActiveIcebergModal else { return }
        let tokEnv = await transport.configIssueToken(opsHash: prompt.opsHash, risk: prompt.risk, ttlSec: 60, locale: localeStore.requestedLocale)
        guard tokEnv.ok, let tok = tokEnv.facts["confirm_token"]?.decode(IcebergConfirmToken.self) else {
            icebergState.lastErrorBanner = localeStore.renderEnvelopeMessage(tokEnv)
            icebergState.notifyChange()
            return
        }
        await executeIcebergAction(prompt.pendingAction, confirmToken: tok.token)
    }

    func cancelIcebergModal() {
        icebergState.r3CooldownTask?.cancel(); icebergState.r3CooldownTask = nil
        icebergState.activeConfirmPrompt = nil; icebergState.r3PhraseInput = ""
        icebergState.r3CooldownRemaining = 0; icebergState.notifyChange()
    }

    // MARK: - 15s Dead-Man's Switch & 5s AI Undo Toast State Machines

    func activateIcebergDeadMan(_ dm: IcebergPendingDeadMan, startTimer: Bool = true) {
        let st = icebergState
        st.deadManTimerTask?.cancel()
        st.activeDeadMan = dm
        st.deadManStatusNotice = nil
        let nowMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        let rem = dm.deadlineMs > nowMs ? Int((dm.deadlineMs - nowMs + 999) / 1000) : Int(max(1, dm.confirmWindowSec))
        st.deadManRemainingSec = max(1, min(rem, Int(max(15, dm.confirmWindowSec))))
        st.notifyChange()
        guard startTimer else { return }
        st.deadManTimerTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                guard let self, self.icebergState.activeDeadMan != nil else { break }
                let expired = self.tickDeadManSecond()
                if expired { await self.rollbackIcebergDeadMan(isAutoTimeout: true); break }
            }
        }
    }

    @discardableResult
    func tickDeadManSecond() -> Bool {
        guard icebergState.activeDeadMan != nil else { return false }
        if icebergState.deadManRemainingSec > 1 { icebergState.deadManRemainingSec -= 1; icebergState.notifyChange(); return false }
        icebergState.deadManRemainingSec = 0; icebergState.notifyChange(); return true
    }

    func confirmIcebergDeadMan() async {
        guard let dm = icebergState.activeDeadMan else { return }
        let env = await transport.configConfirm(txId: dm.txId, locale: localeStore.requestedLocale)
        if env.ok { clearIcebergDeadMan(); flashIcebergApplied(dm.keys.first ?? dm.txId); await refreshIcebergConfig() }
        else { icebergState.lastErrorBanner = localeStore.renderEnvelopeMessage(env); icebergState.notifyChange() }
    }

    func rollbackIcebergDeadMan(isAutoTimeout: Bool = false) async {
        guard let dm = icebergState.activeDeadMan else { return }
        let env = await transport.configRollback(txId: dm.txId, locale: localeStore.requestedLocale)
        clearIcebergDeadMan()
        if isAutoTimeout { icebergState.deadManStatusNotice = localeStore.ui(_Uk.iceberg_rollback_auto_reverted) }
        else if !env.ok { icebergState.lastErrorBanner = localeStore.renderEnvelopeMessage(env) }
        icebergState.notifyChange()
        await refreshIcebergConfig()
    }

    func clearIcebergDeadMan() {
        icebergState.deadManTimerTask?.cancel(); icebergState.deadManTimerTask = nil
        icebergState.activeDeadMan = nil; icebergState.deadManRemainingSec = 0; icebergState.notifyChange()
    }

    func activateIcebergUndoToast(_ toast: IcebergUndoToast, startTimer: Bool = true) {
        let st = icebergState
        st.undoToastTimerTask?.cancel(); st.activeUndoToast = toast; st.undoToastHovered = false; st.undoToastRemainingSec = 5; st.notifyChange()
        guard startTimer else { return }
        st.undoToastTimerTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 1_000_000_000)
                guard let self, self.icebergState.activeUndoToast != nil else { break }
                if self.tickUndoToastSecond() { break }
            }
        }
    }

    @discardableResult
    func tickUndoToastSecond() -> Bool {
        let st = icebergState
        guard st.activeUndoToast != nil else { return true }
        if st.undoToastHovered { return false }
        if st.undoToastRemainingSec > 1 { st.undoToastRemainingSec -= 1; st.notifyChange(); return false }
        dismissIcebergUndoToast(); return true
    }

    func setIcebergUndoToastHovered(_ hovering: Bool) { icebergState.undoToastHovered = hovering }

    func dismissIcebergUndoToast() {
        icebergState.undoToastTimerTask?.cancel(); icebergState.undoToastTimerTask = nil
        icebergState.activeUndoToast = nil; icebergState.undoToastRemainingSec = 0
        icebergState.notifyChange()
    }

    func undoIcebergToast() async {
        guard let toast = icebergState.activeUndoToast else { return }
        dismissIcebergUndoToast()
        await executeIcebergAction(.undo(txId: toast.txId), confirmToken: nil)
    }

    func flashIcebergApplied(_ key: String) {
        icebergState.appliedBadgeTask?.cancel()
        icebergState.appliedIndicatorKey = key; icebergState.notifyChange()
        icebergState.appliedBadgeTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            guard !Task.isCancelled, let self, self.icebergState.appliedIndicatorKey == key else { return }
            self.icebergState.appliedIndicatorKey = nil; self.icebergState.notifyChange()
        }
    }

    @discardableResult
    func syncPrefsToOtherApps(appsDirectory: URL? = nil) -> [String] {
        let synced = sovereignPrefsStore?.syncToOtherApps(appsDirectory: appsDirectory) ?? []
        icebergState.prefsSyncConfirmVisible = false
        icebergState.prefsSyncNotice = synced.isEmpty
            ? localeStore.ui(_Uk.iceberg_prefs_sync_none)
            : localeStore.ui(_Uk.iceberg_prefs_sync_done, "count", "\(synced.count)")
        icebergState.notifyChange()
        return synced
    }

    func exportSanitizedIcebergAuditText() -> String {
        icebergState.auditEntries.map { "[\($0.actorKind.rawValue)] \($0.summary) (\($0.status.rawValue))" }.joined(separator: "\n")
    }
}
