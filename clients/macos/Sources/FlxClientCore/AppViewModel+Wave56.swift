// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Core control actions, consumer auto-save preferences, and secondary hydration helpers on `AppViewModel`.
@MainActor
public extension AppViewModel {
    // MARK: - Control Actions

    func setMode(_ mode: RoutingMode) async {
        let env = await transport.setMode(mode, locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        if env.ok {
            globalPreferredMode = mode
            nodeOverrideStore.saveGlobalPreferredMode(mode)
            isModeOverriddenByNode = false
        }
        appendRuntimeLog(
            category: env.ok ? .rule : .warning,
            source: .rule,
            summary: env.ok
                ? localeStore.ui("logs.ev_mode_set", params: ["mode": localeStore.ui("mode.\(mode.rawValue)")])
                : localeStore.renderEnvelopeMessage(env)
        )
        let prev = isReconcilingModeOverride
        if !env.ok { isReconcilingModeOverride = true }
        defer { isReconcilingModeOverride = prev }
        await refreshIfChanged(force: true)
    }

    func selectNode(_ outboundName: String) async {
        await selectNodeRespectingOverride(outboundName)
    }

    func preemptAiLeases() async {
        let env = await transport.humanPreempt(locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        appendRuntimeLog(
            category: env.ok ? .rule : .warning,
            source: .system,
            summary: env.ok ? localeStore.ui("logs.ev_human_preempt") : localeStore.renderEnvelopeMessage(env)
        )
        await refreshIfChanged(force: true)
    }

    func confirmPendingTransaction() async {
        guard let txId = status?.pendingTx?.txId else { return }
        let env = await transport.confirmTransaction(txId: txId, locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    func rollbackPendingTransaction() async {
        let env = await transport.rollback(
            snapshotId: status?.pendingTx?.snapshotId,
            reason: "macos manual rollback",
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    // MARK: - Consumer Settings Instant Auto-Save (Zero Save Buttons)

    func setThemePreference(_ pref: ThemePreference) async {
        themeController.setPreference(pref)
        _ = FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme())
        let cfgEnv = await transport.configSet(
            key: "general.theme",
            value: .string(pref.rawValue),
            reason: "instant theme auto-save",
            locale: localeStore.requestedLocale
        )
        if cfgEnv.ok {
            _ = sovereignPrefsStore?.reloadNow()
            await refreshIcebergConfig()
        } else {
            _ = sovereignPrefsStore?.write(language: localeStore.preference, theme: pref)
        }
        let env = await transport.setPreferences(
            theme: pref,
            reason: "instant theme auto-save",
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    func setLocalePreference(_ pref: String) async {
        localeStore.setPreference(pref)
        let icebergLang = SovereignPrefs.icebergLanguageCode(localeStore.preference)
        let cfgEnv = await transport.configSet(
            key: "general.language",
            value: .string(icebergLang),
            reason: "instant locale auto-save",
            locale: localeStore.requestedLocale
        )
        if cfgEnv.ok {
            _ = sovereignPrefsStore?.reloadNow()
            await refreshIcebergConfig()
        } else {
            _ = sovereignPrefsStore?.write(language: localeStore.preference, theme: themeController.preference)
        }
        let env = await transport.setPreferences(
            localePref: localeStore.preference,
            reason: "instant locale auto-save",
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    /// Starts local hot sync watching this app's isolated `~/.config/sovereign/apps/flx/config.json`.
    func startSovereignPrefsSync() {
        guard let store = sovereignPrefsStore else { return }
        store.setOnExternalChange { [weak self] prefs in
            guard let self else { return }
            self.applyExternalSovereignPrefs(prefs)
        }
        store.startWatching()
    }

    func stopSovereignPrefsSync() {
        sovereignPrefsStore?.setOnExternalChange(nil)
        sovereignPrefsStore?.stopWatching()
    }

    /// Applies an external `sovereign.prefs.v1` change without writing back (zero loop)
    /// while keeping Dock icon strictly bound to macOS system appearance.
    func applyExternalSovereignPrefs(_ prefs: SovereignPrefs) {
        let nextTheme = prefs.themePreference
        let themeChanged = themeController.preference != nextTheme
        if themeChanged {
            themeController.setPreference(nextTheme)
        }
        let nextLang = prefs.language
        let langChanged = localeStore.preference.caseInsensitiveCompare(nextLang) != .orderedSame
        if langChanged {
            localeStore.setPreference(nextLang)
        }
        _ = FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme())
        guard themeChanged || langChanged else { return }
        Task { [weak self] in
            guard let self else { return }
            _ = await self.transport.setPreferences(
                theme: themeChanged ? nextTheme : nil,
                localePref: langChanged ? self.localeStore.preference : nil,
                reason: "sovereign prefs hot sync",
                locale: self.localeStore.requestedLocale
            )
        }
    }

    // MARK: - Secondary Hydration & Self-Heal

    func fetchSysProxyStatus() async {
        let spEnv = await transport.sysproxyStatus(locale: localeStore.requestedLocale)
        if spEnv.ok, let decoded = spEnv.facts.decode(SysProxyStatusReport.self) {
            sysProxyStatus = decoded
        }
    }

    func fetchDevicesCollections() async {
        let locale = localeStore.requestedLocale
        let mPeers = await transport.meshPeers(locale: locale)
        if mPeers.ok {
            if let decoded = mPeers.facts["peers"]?.decode([MeshPeerRecord].self) { meshPeers = decoded }
            if let trusted = mPeers.facts["trusted_peers"]?.decode([TrustedPeerView].self) { trustedPeers = trusted }
        }
        let lStatus = await transport.liquidStatus(locale: locale)
        if lStatus.ok, let decoded = lStatus.facts["liquid"]?.decode(LiquidStatusSnapshot.self) { liquidStatus = decoded }
        let pPending = await transport.pairPending(locale: locale)
        if pPending.ok, let decoded = pPending.facts["pending"]?.decode([PendingPairRequest].self) { pendingPairRequests = decoded }
        let fwDiag = await transport.firewallDiagnose(os: "macos", locale: locale)
        if fwDiag.ok, let decoded = fwDiag.facts["firewall"]?.decode(FirewallDiagnosis.self) { firewallDiagnosis = decoded }
        await fetchCircles()
    }

    func fetchAdvancedCollections() async {
        let locale = localeStore.requestedLocale
        await fetchSysProxyStatus()
        let audit = await transport.listAudit(locale: locale)
        if audit.ok, let decoded = audit.facts["entries"]?.decode([AuditEntry].self) {
            auditEntries = decoded
        }
    }

    func runSelfHeal(target: String? = nil) async {
        let resolvedTarget = (target ?? healTargetInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !resolvedTarget.isEmpty else { return }
        isHealing = true
        defer { isHealing = false }

        let env = await transport.runHeal(target: resolvedTarget, locale: localeStore.requestedLocale)
        lastEnvelope = env
        if env.ok, let report = env.facts["report"]?.decode(HealReport.self) {
            lastHealReport = report
            dismissToast()
            appendRuntimeLog(
                category: report.state.isVerifiedHealthy ? .connection : .warning,
                source: .system,
                summary: report.state.isVerifiedHealthy
                    ? localeStore.ui("logs.ev_heal_ok", params: ["ms": "\(report.verifiedRttMs ?? 0)"])
                    : localeStore.ui("logs.ev_heal_fail")
            )
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            showToast(errText, tone: .error, logToRuntime: true)
        }
    }

    /// Remaining seconds for an expiring lease or isolated proxy.
    func remainingSeconds(until expiresAtMs: UInt64) -> Int {
        let nowMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        if expiresAtMs <= nowMs { return 0 }
        return Int((expiresAtMs - nowMs + 999) / 1000)
    }
}
