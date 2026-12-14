// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Devices & Advanced settings hydration helpers on `AppViewModel`.
@MainActor
public extension AppViewModel {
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

        let (mPeers, lStatus) = await (meshPeersEnv, liquidEnv)
        if mPeers.ok, let decoded = mPeers.facts["peers"]?.decode([MeshPeerRecord].self) {
            meshPeers = decoded
        }
        if lStatus.ok, let decoded = lStatus.facts["liquid"]?.decode(LiquidStatusSnapshot.self) {
            liquidStatus = decoded
        }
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
            bannerMessage = nil
            isBannerError = false
        } else {
            bannerMessage = localeStore.renderEnvelopeMessage(env)
            isBannerError = true
        }
    }

    /// Remaining seconds for an expiring lease or isolated proxy.
    func remainingSeconds(until expiresAtMs: UInt64) -> Int {
        let nowMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        if expiresAtMs <= nowMs { return 0 }
        return Int((expiresAtMs - nowMs + 999) / 1000)
    }
}
