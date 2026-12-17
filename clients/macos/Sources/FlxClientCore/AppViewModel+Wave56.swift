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
        _ = sovereignPrefsStore?.write(language: localeStore.preference, theme: pref)
        _ = FlxRuntimeAppIconSync.shared.sync(for: SystemAppearanceResolver.currentTheme())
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
        _ = sovereignPrefsStore?.write(language: localeStore.preference, theme: themeController.preference)
        let env = await transport.setPreferences(
            localePref: localeStore.preference,
            reason: "instant locale auto-save",
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    /// Starts millisecond cross-app hot sync watching `~/.config/sovereign/prefs.json`.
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
        async let meshPeersEnv = transport.meshPeers(locale: locale)
        async let liquidEnv = transport.liquidStatus(locale: locale)
        async let pendingEnv = transport.pairPending(locale: locale)
        async let firewallEnv = transport.firewallDiagnose(os: "macos", locale: locale)

        let (mPeers, lStatus, pPending, fwDiag) = await (meshPeersEnv, liquidEnv, pendingEnv, firewallEnv)
        if mPeers.ok {
            if let decoded = mPeers.facts["peers"]?.decode([MeshPeerRecord].self) {
                meshPeers = decoded
            }
            if let trusted = mPeers.facts["trusted_peers"]?.decode([TrustedPeerView].self) {
                trustedPeers = trusted
            }
        }
        if lStatus.ok, let decoded = lStatus.facts["liquid"]?.decode(LiquidStatusSnapshot.self) {
            liquidStatus = decoded
        }
        if pPending.ok, let decoded = pPending.facts["pending"]?.decode([PendingPairRequest].self) {
            pendingPairRequests = decoded
        }
        if fwDiag.ok, let decoded = fwDiag.facts["firewall"]?.decode(FirewallDiagnosis.self) {
            firewallDiagnosis = decoded
        }
        await fetchCircles()
    }

    func fetchAdvancedCollections() async {
        let locale = localeStore.requestedLocale
        async let spEnv = transport.sysproxyStatus(locale: locale)
        async let auditEnv = transport.listAudit(locale: locale)

        let (sp, audit) = await (spEnv, auditEnv)
        if sp.ok, let decoded = sp.facts.decode(SysProxyStatusReport.self) {
            sysProxyStatus = decoded
        }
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
