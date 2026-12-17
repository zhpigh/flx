// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 8/10B Liquid Mesh & `flx://pair` One-Click Pairing orchestration on `AppViewModel`.
/// L-014 Security Invariant: `activePairSession.uri` is held transiently in memory only,
/// never persisted to `UserDefaults`/disk and never retained in `lastEnvelope` or logs.
@MainActor
public extension AppViewModel {
    func fetchWave8Collections() async {
        let env = await transport.liquidStatus(locale: localeStore.requestedLocale)
        if env.ok, let decoded = env.facts["liquid"]?.decode(LiquidStatusSnapshot.self) {
            liquidStatus = decoded
        }
    }

    func resolveLiquidRoute(target: String? = nil) async {
        let resolved = (target ?? liquidProbeTarget).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !resolved.isEmpty else { return }
        isResolvingLiquidRoute = true
        defer { isResolvingLiquidRoute = false }

        let env = await transport.liquidRoute(
            target: resolved,
            locale: localeStore.requestedLocale
        )
        if env.ok, let decision = env.facts["decision"]?.decode(LiquidRouteDecision.self) {
            lastLiquidDecision = decision
            liquidError = nil
        } else {
            liquidError = localeStore.renderEnvelopeMessage(env)
        }
    }

    func setShareEgressPolicy(_ policy: ShareEgressPolicy) async {
        isUpdatingLiquidPolicy = true
        defer { isUpdatingLiquidPolicy = false }

        let env = await transport.liquidPolicy(
            shareEgress: policy,
            reason: "macos share_egress switch",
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

    func createPairingCode(relayUrl: String? = nil, ttlSecs: UInt64? = nil) async {
        let trimmedRelay = (relayUrl ?? pairRelayInput).trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveRelay: String? = (trimmedRelay.isEmpty || (ttlSecs == nil && trimmedRelay == "https://relay.flx.example"))
            ? nil
            : trimmedRelay

        isCreatingPair = true
        pairCopied = false
        defer { isCreatingPair = false }

        let env = await transport.pairCreate(
            relayUrl: effectiveRelay,
            ttlSecs: ttlSecs,
            locale: localeStore.requestedLocale
        )
        // L-014: Strip plaintext pairing secrets before retaining envelope in general UI state.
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
        pairSheetInitialJoinMode = false
        lastPairInspectResult = nil
        pairJoinError = nil
        isPairSheetPresented = false
        if let env = lastEnvelope {
            lastEnvelope = env.redactingPairingUri()
        }
    }

    /// Format a compact, human-readable short pairing code from `routingTag` (e.g. `A1B2-C3D4-E5F6-0718`).
    static func formatShortPairingCode(from routingTag: String) -> String {
        let cleaned = routingTag.uppercased().filter { $0.isLetter || $0.isNumber }
        guard !cleaned.isEmpty else { return "—" }
        var groups: [String] = []
        var idx = cleaned.startIndex
        while idx < cleaned.endIndex {
            let end = cleaned.index(idx, offsetBy: 4, limitedBy: cleaned.endIndex) ?? cleaned.endIndex
            groups.append(String(cleaned[idx..<end]))
            idx = end
        }
        return groups.joined(separator: "-")
    }

    /// Verify a pasted/scanned `flx://pair?...` URI against the real backend `pair.inspect` RPC
    /// (zero mock/fake peers; refreshes mesh state on verified result).
    @discardableResult
    func inspectAndJoinPairingUri(_ rawUri: String) async -> PairInspectResult? {
        let trimmed = rawUri.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        isJoiningPair = true
        pairJoinError = nil
        lastPairInspectResult = nil
        defer { isJoiningPair = false }

        let env = await transport.pairInspect(uri: trimmed, locale: localeStore.requestedLocale)
        let safeEnv = env.redactingPairingUri()
        lastEnvelope = safeEnv
        if env.ok, let inspected = env.facts.decode(PairInspectResult.self), inspected.valid {
            lastPairInspectResult = inspected
            pairJoinError = nil
            appendRuntimeLog(
                category: .connection,
                source: .system,
                summary: inspected.neverExpires == true
                    ? localeStore.ui("pair.join_verified_permanent")
                    : localeStore.ui(
                        "pair.join_verified",
                        params: ["secs": "\(inspected.expiresInSecs)"]
                    ),
                detail: inspected.relayUrl.isEmpty ? (inspected.shortCode ?? "") : inspected.relayUrl
            )
            await fetchDevicesCollections()
            return inspected
        } else {
            let errText = safeEnv.diagnostic ?? localeStore.renderEnvelopeMessage(safeEnv)
            pairJoinError = errText
            return nil
        }
    }

    /// Pin traffic through a specific paired device via real `liquid.policy` (`pin_peer_id`).
    func pinTrafficViaPeer(_ peer: MeshPeerRecord, target: String? = nil) async {
        let probeTarget = (target ?? liquidProbeTarget).trimmingCharacters(in: .whitespacesAndNewlines)
        let fallbackTarget: String = {
            guard let node = activeOutboundNode, !node.isBuiltin, !node.isInfoNode else { return "" }
            let host = node.server.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !host.isEmpty, node.port > 0 else { return "" }
            let formattedHost = (host.contains(":") && !host.hasPrefix("[")) ? "[\(host)]" : host
            return "\(formattedHost):\(node.port)"
        }()
        let effectiveTarget = probeTarget.isEmpty ? fallbackTarget : probeTarget
        guard !effectiveTarget.isEmpty else {
            let hint = localeStore.ui("devices.pin_target_required")
            liquidError = hint
            showToast(hint, tone: .info, page: .devices, logToRuntime: false)
            return
        }
        isUpdatingLiquidPolicy = true
        defer { isUpdatingLiquidPolicy = false }

        let env = await transport.liquidPolicy(
            pinTarget: effectiveTarget,
            pinPeerId: peer.identity.nodeId,
            ttlSecs: 300,
            reason: "macos borrow egress via paired device",
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let updated = env.facts["liquid"]?.decode(LiquidStatusSnapshot.self) {
            liquidStatus = updated
            liquidError = nil
            showToast(
                localeStore.ui("devices.borrowed_toast", params: ["device": peer.identity.hostname]),
                tone: .success,
                logToRuntime: true
            )
            await resolveLiquidRoute(target: effectiveTarget)
        } else {
            let errText = env.diagnostic ?? localeStore.renderEnvelopeMessage(env)
            liquidError = errText
            showToast(errText, tone: .error, logToRuntime: true)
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
    /// L-014: Return a copy with plaintext pairing secrets stripped before storing in `lastEnvelope`.
    func redactingPairingUri() -> ResponseEnvelope {
        guard case .object(var dict) = facts else { return self }
        var changed = false
        for key in ["uri", "pair_link", "qr_payload", "short_code", "credential"] {
            if dict.removeValue(forKey: key) != nil {
                changed = true
            }
        }
        guard changed else { return self }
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
