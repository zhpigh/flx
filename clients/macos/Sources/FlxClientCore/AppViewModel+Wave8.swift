// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 8 Liquid Mesh & `flx://pair` One-Click Pairing orchestration on `AppViewModel`.
/// L-014 Security Invariant: `activePairSession.uri` is held transiently in memory only,
/// never persisted to `UserDefaults`/disk and never printed to console/audit logs.
@MainActor
public extension AppViewModel {
    func fetchWave8Collections() async {
        let locale = localeStore.requestedLocale
        let env = await transport.call(
            method: "liquid.status",
            params: .object([:]),
            locale: locale
        )
        if env.ok, let decoded = env.facts["liquid"]?.decode(LiquidStatusSnapshot.self) {
            liquidStatus = decoded
        }
    }

    func probeLiquidRoute(target: String? = nil, qosClass: QosClass? = nil) async {
        let resolvedTarget = (target ?? liquidTargetInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !resolvedTarget.isEmpty else { return }
        let resolvedQos = qosClass ?? liquidQosClass

        isProbingLiquid = true
        defer { isProbingLiquid = false }

        let env = await transport.call(
            method: "liquid.route",
            params: .object([
                "target": .string(resolvedTarget),
                "qos_class": .string(resolvedQos.wireRequestParam)
            ]),
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let decision = env.facts["decision"]?.decode(LiquidRouteDecision.self) {
            lastLiquidDecision = decision
            liquidError = nil
        } else {
            liquidError = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        }
    }

    func setShareEgressPolicy(_ policy: ShareEgressPolicy) async {
        isUpdatingLiquidPolicy = true
        defer { isUpdatingLiquidPolicy = false }

        let env = await transport.call(
            method: "liquid.policy",
            params: .object([
                "share_egress": .string(policy.rawValue),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "client_plane": .string("user"),
                "trust": .string("trusted_user"),
                "reason": .string("macos share_egress switch")
            ]),
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let updated = env.facts["liquid"]?.decode(LiquidStatusSnapshot.self) {
            liquidStatus = updated
            liquidError = nil
            await refreshIfChanged(force: true)
        } else {
            liquidError = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
        }
    }

    func createPairingCode(relayUrl: String? = nil, ttlSecs: UInt64 = 300) async {
        let trimmedRelay = (relayUrl ?? pairRelayInput).trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveRelay = trimmedRelay.isEmpty ? "https://relay.flx.example" : trimmedRelay

        isCreatingPair = true
        pairCopied = false
        defer { isCreatingPair = false }

        let env = await transport.call(
            method: "pair.create",
            params: .object([
                "relay_url": .string(effectiveRelay),
                "ttl_secs": .int(Int64(ttlSecs)),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "trust": .string("trusted_user"),
                "reason": .string("macos one-click pair")
            ]),
            locale: localeStore.requestedLocale
        )
        // L-014: Strip plaintext `facts["uri"]` before retaining envelope in general UI state.
        let safeEnv = env.redactingPairingUri()
        lastEnvelope = safeEnv
        if env.ok, let created = env.facts.decode(PairCreateResult.self) {
            activePairSession = created
            pairError = nil
        } else {
            activePairSession = nil
            pairError = safeEnv.diagnostic ?? localeStore.renderEnvelopeMessage(safeEnv)
        }
    }

    func clearPairingCode() {
        activePairSession = nil
        pairError = nil
        pairCopied = false
        if let env = lastEnvelope {
            lastEnvelope = env.redactingPairingUri()
        }
    }

    /// Remaining seconds for the active in-memory `flx://pair` session.
    func remainingPairSeconds(for session: PairCreateResult) -> Int {
        let nowSecs = UInt64(max(0, nowProvider().timeIntervalSince1970))
        if session.expiresAt <= nowSecs { return 0 }
        return Int(session.expiresAt - nowSecs)
    }
}

public extension ResponseEnvelope {
    /// L-014: Return a copy with plaintext `facts["uri"]` stripped before storing in `lastEnvelope`.
    func redactingPairingUri() -> ResponseEnvelope {
        guard case .object(var dict) = facts, dict.removeValue(forKey: "uri") != nil else {
            return self
        }
        return ResponseEnvelope(
            ok: ok,
            code: code,
            stepId: stepId,
            retryable: retryable,
            facts: .object(dict),
            activeLocale: activeLocale,
            direction: direction,
            messageKey: messageKey,
            params: params,
            message: message,
            nextAction: nextAction,
            diagnostic: diagnostic
        )
    }
}
