// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 5 & Wave 6 control-plane orchestration on `AppViewModel`:
/// - One-click self-heal (`heal.run`) with strict End-State Truth
/// - Universal Mesh (`mesh.status`, `mesh.peers`, `mesh.expose`) with default-deny `PortExposureAcl`
/// - Universal paste-to-import (`nodes.import`) with weak-crypto `legacy_warnings`
/// - Read-only OS system proxy & capture mode status (`sysproxy.status`)
@MainActor
public extension AppViewModel {
    func fetchWave56Collections() async {
        let locale = localeStore.requestedLocale
        async let meshStatusEnv = transport.call(method: "mesh.status", params: .object([:]), locale: locale)
        async let meshPeersEnv = transport.call(method: "mesh.peers", params: .object([:]), locale: locale)
        async let sysProxyEnv = transport.call(method: "sysproxy.status", params: .object([:]), locale: locale)

        let (mStatus, mPeers, spEnv) = await (meshStatusEnv, meshPeersEnv, sysProxyEnv)

        if mStatus.ok, let decoded = mStatus.facts["mesh"]?.decode(MeshStatusSnapshot.self) {
            meshStatus = decoded
        }
        if mPeers.ok, let decoded = mPeers.facts["peers"]?.decode([MeshPeerRecord].self) {
            meshPeers = decoded
        }
        if spEnv.ok, let decoded = spEnv.facts.decode(SysProxyStatusReport.self) {
            sysProxyStatus = decoded
        }
    }

    func runSelfHeal(target: String? = nil) async {
        let resolvedTarget = (target ?? healTargetInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !resolvedTarget.isEmpty else { return }
        isHealing = true
        defer { isHealing = false }

        let env = await transport.call(
            method: "heal.run",
            params: .object([
                "target": .string(resolvedTarget),
                "timeout_ms": .int(1500),
                "min_throughput_kbps": .int(100),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("macos one-click self-heal")
            ]),
            locale: localeStore.requestedLocale
        )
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

    func exposeMeshPort(
        port: UInt16,
        label: String,
        allowedPeers: [String] = [],
        allowHighRisk: Bool = false
    ) async {
        let trimmedLabel = label.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveLabel = trimmedLabel.isEmpty ? "mesh-service" : trimmedLabel

        let env = await transport.call(
            method: "mesh.expose",
            params: .object([
                "port": .int(Int64(port)),
                "allowed_peers": .array(allowedPeers.map { .string($0) }),
                "label": .string(effectiveLabel),
                "allow_high_risk": .bool(allowHighRisk),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("macos mesh port expose")
            ]),
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok {
            meshExposeWarning = nil
            await fetchWave56Collections()
            await refreshIfChanged(force: true)
        } else {
            meshExposeWarning = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        }
    }

    func importPastedConfig(_ payload: String? = nil) async {
        let raw = (payload ?? importPayloadInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !raw.isEmpty else { return }
        isImporting = true
        defer { isImporting = false }

        let env = await transport.call(
            method: "nodes.import",
            params: .object([
                "payload": .string(raw),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("macos paste import")
            ]),
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let result = env.facts.decode(NodesImportResult.self) {
            lastImportResult = result
            lastImportError = nil
            await refreshIfChanged(force: true)
        } else {
            lastImportError = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        }
    }

    /// Truthful effective capture mode badge combining TUN capability and read-only OS sysproxy state.
    var effectiveCaptureModeLabel: String {
        if let tunMode = status?.tunCapability?.effectiveMode {
            if tunMode == .tunActive {
                return tunMode.shortLabel
            }
            if sysProxyStatus?.managedActive == true {
                return CaptureMode.sysProxyFallback.shortLabel
            }
            return tunMode.shortLabel
        }
        if sysProxyStatus?.managedActive == true {
            return CaptureMode.sysProxyFallback.shortLabel
        }
        return CaptureMode.mixedFallback.shortLabel
    }

    /// Extract ISO 3166-1 alpha-2 region code (e.g., `JP`, `US`, `SG`, `DE`) from node name.
    /// Strictly monospace ASCII codes; zero flag emoji.
    static func isoCode(for outboundName: String) -> String {
        let upper = outboundName.uppercased()
        if upper == "DIRECT" { return "DR" }
        if upper == "REJECT" { return "RJ" }
        let known = ["JP", "US", "SG", "DE", "HK", "TW", "GB", "UK", "NL", "FR", "KR", "CA", "AU", "CH", "SE"]
        let tokens = upper.split(whereSeparator: { !$0.isLetter }).map(String.init)
        for token in tokens where known.contains(token) {
            return token
        }
        if upper.contains("TOKYO") || upper.contains("OSAKA") { return "JP" }
        if upper.contains("SINGAPORE") { return "SG" }
        if upper.contains("FRANKFURT") || upper.contains("BERLIN") { return "DE" }
        if upper.contains("NEWYORK") || upper.contains("LOSANGELES") || upper.contains("SILICON") { return "US" }
        let letters = upper.filter(\.isLetter)
        return String(letters.prefix(2)).isEmpty ? "EX" : String(letters.prefix(2))
    }

    /// Remaining seconds for an expiring lease or isolated proxy.
    func remainingSeconds(until expiresAtMs: UInt64) -> Int {
        let nowMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        if expiresAtMs <= nowMs { return 0 }
        return Int((expiresAtMs - nowMs + 999) / 1000)
    }
}
