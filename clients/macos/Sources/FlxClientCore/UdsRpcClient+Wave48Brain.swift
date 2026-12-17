// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Single compact `brain.*` UDS RPC helper + lossless `brains.json` dictionary codec.
public extension FlxRpcTransport {
    func callBrainRpc(_ method: String, extra: [String: JSONValue] = [:], locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallActor(self, method, extra, actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }
}

internal enum SovereignBrainCodec {
    @inline(never) private static func _s(_ d: NSDictionary, _ k: String) -> String? { d[k] as? String }
    @inline(never) private static func _b(_ d: NSDictionary, _ k: String, _ def: Bool = false) -> Bool { (d[k] as? NSNumber)?.boolValue ?? def }
    @inline(never) private static func _i(_ d: NSDictionary, _ k: String, _ def: Int64 = 0) -> Int64 { (d[k] as? NSNumber)?.int64Value ?? def }
    @inline(never) private static func _f(_ d: NSDictionary, _ k: String) -> Double? { (d[k] as? NSNumber)?.doubleValue }
    @inline(never) private static func _ss(_ d: NSDictionary, _ k: String) -> [String] { (d[k] as? [String]) ?? [] }
    @inline(never) private static func _d(_ d: NSDictionary, _ k: String) -> NSDictionary { (d[k] as? NSDictionary) ?? NSDictionary() }
    @inline(never) private static func _a(_ d: NSDictionary, _ k: String) -> [NSDictionary] { (d[k] as? [NSDictionary]) ?? [] }
    @inline(never) private static func _put(_ d: NSMutableDictionary, _ k: String, _ v: Any?) { if let v { d[k] = v } }

    @inline(never)
    static func parseConfig(_ dict: [String: Any]) -> SovereignBrainConfig {
        let d = dict as NSDictionary
        let slots = _d(d, "scenario_slots")
        let budget = _d(d, "budget")
        var endpoints: [BrainEndpointEntry] = []
        for ep in _a(d, "endpoints") {
            guard let id = _s(ep, "id"), !id.isEmpty else { continue }
            var models: [BrainModelEntry] = []
            for m in _a(ep, "models") {
                guard let mid = _s(m, "id"), !mid.isEmpty else { continue }
                let b = _d(m, "benchmark")
                models.append(BrainModelEntry(
                    id: mid, displayName: _s(m, "display_name") ?? mid, capabilities: _ss(m, "capabilities"),
                    supportsReasoning: _b(m, "supports_reasoning"), deprecated: _b(m, "deprecated"),
                    suggestedReplacement: _s(m, "suggested_replacement"), benchStatus: _s(b, "status"),
                    ttftMs: _f(b, "ttft_ms"), tokPerSec: _f(b, "tok_per_sec")
                ))
            }
            var accSlots: [BrainAccountSlot] = []
            for s in _a(ep, "account_slots") {
                guard let sid = _s(s, "slot_id") else { continue }
                let stObj = _d(s, "status")
                accSlots.append(BrainAccountSlot(
                    slotId: sid, label: _s(s, "label") ?? sid,
                    state: _s(stObj, "state") ?? _s(s, "status") ?? "active",
                    cooldownUntilMs: (stObj["until_epoch_ms"] as? NSNumber)?.int64Value,
                    vaultKeyRef: _s(s, "vault_key_ref")
                ))
            }
            endpoints.append(BrainEndpointEntry(
                id: id, displayName: _s(ep, "display_name") ?? id,
                kind: BrainEndpointKind(rawValue: _s(ep, "kind") ?? "") ?? .localTool,
                provider: _s(ep, "provider") ?? id, brandIconId: _s(ep, "brand_icon_id"),
                enabled: _b(ep, "enabled", true), baseUrl: _s(ep, "base_url"),
                selectedModelId: _s(ep, "selected_model_id"), models: models,
                capabilities: _ss(ep, "capabilities"), accountSlots: accSlots,
                networkRoute: BrainNetworkRoute.parse(_s(ep, "network_route")),
                externalGuardrail: BrainExternalGuardrail.parse(_s(ep, "external_guardrail")),
                installed: _b(ep, "installed"), loggedIn: _b(ep, "logged_in")
            ))
        }
        var parsedSlots: [String: String] = [:]
        for case let (k as String, v as String) in slots where !v.isEmpty { parsedSlots[k] = v }
        return SovereignBrainConfig(
            schema: _s(d, "schema") ?? SovereignBrainConfig.schemaVersion,
            revision: _i(d, "revision", 1), primaryEndpointId: _s(d, "primary_endpoint_id"),
            reasoningEffort: BrainReasoningEffort.parse(_s(d, "reasoning_effort")),
            quotaFailoverEnabled: _b(d, "quota_failover_enabled", true), scenarioSlots: parsedSlots,
            budgetEnabled: _b(budget, "enabled"), budgetDailyUsdCap: _f(budget, "daily_usd_cap"),
            budgetAutoDegradeToLocal: _b(budget, "auto_degrade_to_local", true),
            endpoints: endpoints, updatedAtEpochMs: _i(d, "updated_at_epoch_ms")
        )
    }

    @inline(never)
    static func mergeConfig(_ cfg: SovereignBrainConfig, into root: inout [String: Any]) {
        let m = NSMutableDictionary(dictionary: root)
        m["schema"] = cfg.schema; m["revision"] = cfg.revision
        if let p = cfg.primaryEndpointId { m["primary_endpoint_id"] = p } else { m.removeObject(forKey: "primary_endpoint_id") }
        m["reasoning_effort"] = cfg.reasoningEffort.rawValue
        m["quota_failover_enabled"] = cfg.quotaFailoverEnabled
        m["updated_at_epoch_ms"] = cfg.updatedAtEpochMs

        let slots = NSMutableDictionary(dictionary: _d(m, "scenario_slots"))
        for k in ["daily_thinking", "realtime_live", "fast_translate", "vision_gui", "privacy_local"] {
            if let v = cfg.scenarioSlots[k] { slots[k] = v } else { slots.removeObject(forKey: k) }
        }
        m["scenario_slots"] = slots

        let budget = NSMutableDictionary(dictionary: _d(m, "budget"))
        budget["enabled"] = cfg.budgetEnabled; budget["auto_degrade_to_local"] = cfg.budgetAutoDegradeToLocal
        _put(budget, "daily_usd_cap", cfg.budgetDailyUsdCap)
        m["budget"] = budget

        var existingById: [String: NSDictionary] = [:]
        for e in _a(m, "endpoints") { if let id = _s(e, "id") { existingById[id] = e } }
        let outEps = NSMutableArray()
        for ep in cfg.endpoints {
            let obj = existingById[ep.id].map { NSMutableDictionary(dictionary: $0) } ?? NSMutableDictionary()
            obj["id"] = ep.id; obj["display_name"] = ep.displayName; obj["kind"] = ep.kind.rawValue
            obj["provider"] = ep.provider; obj["enabled"] = ep.enabled; obj["installed"] = ep.installed
            obj["logged_in"] = ep.loggedIn; obj["network_route"] = ep.networkRoute.rawValue
            _put(obj, "brand_icon_id", ep.brandIconId); _put(obj, "base_url", ep.baseUrl); _put(obj, "selected_model_id", ep.selectedModelId)
            if ep.kind == .externalAgent { obj["external_guardrail"] = ep.externalGuardrail.rawValue }
            if obj["models"] == nil { obj["models"] = [] }
            if obj["capabilities"] == nil { obj["capabilities"] = ep.capabilities }
            if !ep.accountSlots.isEmpty {
                var prev: [String: NSDictionary] = [:]
                for s in _a(obj, "account_slots") { if let sid = _s(s, "slot_id") { prev[sid] = s } }
                let outSlots = NSMutableArray()
                for sl in ep.accountSlots {
                    let so = prev[sl.slotId].map { NSMutableDictionary(dictionary: $0) } ?? NSMutableDictionary()
                    so["slot_id"] = sl.slotId; so["label"] = sl.label
                    let st = NSMutableDictionary(dictionary: _d(so, "status"))
                    st["state"] = sl.state; _put(st, "until_epoch_ms", sl.cooldownUntilMs)
                    so["status"] = st; outSlots.add(so)
                }
                obj["account_slots"] = outSlots
            }
            outEps.add(obj)
        }
        m["endpoints"] = outEps
        stripPlaintextSecretsObj(m)
        if let converted = m as? [String: Any] { root = converted }
    }

    @inline(never)
    static func stripPlaintextSecrets(_ dict: inout [String: Any]) {
        let m = NSMutableDictionary(dictionary: dict)
        stripPlaintextSecretsObj(m)
        if let converted = m as? [String: Any] { dict = converted }
    }

    @inline(never)
    private static func stripPlaintextSecretsObj(_ m: NSMutableDictionary) {
        let forbidden = ["api_key", "apiKey", "secret", "token", "password", "raw_key"]
        for k in forbidden { m.removeObject(forKey: k) }
        for case let k as String in Array(m.allKeys) {
            if let sub = m[k] as? NSDictionary {
                let copy = NSMutableDictionary(dictionary: sub); stripPlaintextSecretsObj(copy); m[k] = copy
            } else if let arr = m[k] as? [NSDictionary] {
                let out = NSMutableArray()
                for item in arr { let copy = NSMutableDictionary(dictionary: item); stripPlaintextSecretsObj(copy); out.add(copy) }
                m[k] = out
            }
        }
    }
}
