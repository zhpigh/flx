// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Thin `brain.*` UDS RPC forwarder + lossless `brains.json` dictionary codec.
public extension FlxRpcTransport {
    func callBrainRpc(_ method: String, extra: [String: JSONValue] = [:], locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallActor(self, method, extra, actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }
}

internal enum SovereignBrainCodec {
    private static func str(_ d: NSDictionary, _ k: String) -> String? { d[k] as? String }
    private static func bool(_ d: NSDictionary, _ k: String, _ def: Bool = false) -> Bool { (d[k] as? NSNumber)?.boolValue ?? def }
    private static func int64(_ d: NSDictionary, _ k: String, _ def: Int64 = 0) -> Int64 { (d[k] as? NSNumber)?.int64Value ?? def }
    private static func dbl(_ d: NSDictionary, _ k: String) -> Double? { (d[k] as? NSNumber)?.doubleValue }
    private static func sub(_ d: NSDictionary, _ k: String) -> NSDictionary { (d[k] as? NSDictionary) ?? NSDictionary() }
    private static func arr(_ d: NSDictionary, _ k: String) -> [NSDictionary] { (d[k] as? [NSDictionary]) ?? [] }
    private static func put(_ d: NSMutableDictionary, _ k: String, _ v: Any?) { if let v { d[k] = v } }

    static func parseConfig(_ dict: [String: Any]) -> SovereignBrainConfig {
        let d = dict as NSDictionary
        let budget = sub(d, "budget")
        let endpoints: [BrainEndpointEntry] = arr(d, "endpoints").compactMap { ep in
            guard let id = str(ep, "id"), !id.isEmpty else { return nil }
            let models: [BrainModelEntry] = arr(ep, "models").compactMap { m in
                guard let mid = str(m, "id"), !mid.isEmpty else { return nil }
                let b = sub(m, "benchmark")
                return BrainModelEntry(
                    id: mid, displayName: str(m, "display_name") ?? mid, capabilities: (m["capabilities"] as? [String]) ?? [],
                    supportsReasoning: bool(m, "supports_reasoning"), deprecated: bool(m, "deprecated"),
                    suggestedReplacement: str(m, "suggested_replacement"), benchStatus: str(b, "status"),
                    ttftMs: dbl(b, "ttft_ms"), tokPerSec: dbl(b, "tok_per_sec")
                )
            }
            let accSlots: [BrainAccountSlot] = arr(ep, "account_slots").compactMap { s in
                guard let sid = str(s, "slot_id") else { return nil }
                let stObj = sub(s, "status")
                return BrainAccountSlot(
                    slotId: sid, label: str(s, "label") ?? sid,
                    state: str(stObj, "state") ?? str(s, "status") ?? "active",
                    cooldownUntilMs: (stObj["until_epoch_ms"] as? NSNumber)?.int64Value,
                    vaultKeyRef: str(s, "vault_key_ref")
                )
            }
            return BrainEndpointEntry(
                id: id, displayName: str(ep, "display_name") ?? id,
                kind: BrainEndpointKind(rawValue: str(ep, "kind") ?? "") ?? .localTool,
                provider: str(ep, "provider") ?? id, brandIconId: str(ep, "brand_icon_id"),
                enabled: bool(ep, "enabled", true), baseUrl: str(ep, "base_url"),
                selectedModelId: str(ep, "selected_model_id"), models: models,
                capabilities: (ep["capabilities"] as? [String]) ?? [], accountSlots: accSlots,
                networkRoute: BrainNetworkRoute.parse(str(ep, "network_route")),
                externalGuardrail: BrainExternalGuardrail.parse(str(ep, "external_guardrail")),
                installed: bool(ep, "installed"), loggedIn: bool(ep, "logged_in")
            )
        }
        var parsedSlots: [String: String] = [:]
        for case let (k as String, v as String) in sub(d, "scenario_slots") where !v.isEmpty { parsedSlots[k] = v }
        return SovereignBrainConfig(
            schema: str(d, "schema") ?? SovereignBrainConfig.schemaVersion,
            revision: int64(d, "revision", 1), primaryEndpointId: str(d, "primary_endpoint_id"),
            reasoningEffort: BrainReasoningEffort.parse(str(d, "reasoning_effort")),
            quotaFailoverEnabled: bool(d, "quota_failover_enabled", true), scenarioSlots: parsedSlots,
            budgetEnabled: bool(budget, "enabled"), budgetDailyUsdCap: dbl(budget, "daily_usd_cap"),
            budgetAutoDegradeToLocal: bool(budget, "auto_degrade_to_local", true),
            endpoints: endpoints, updatedAtEpochMs: int64(d, "updated_at_epoch_ms")
        )
    }

    static func mergeConfig(_ cfg: SovereignBrainConfig, into root: inout [String: Any]) {
        let m = NSMutableDictionary(dictionary: root)
        m["schema"] = cfg.schema; m["revision"] = cfg.revision
        if let p = cfg.primaryEndpointId { m["primary_endpoint_id"] = p } else { m.removeObject(forKey: "primary_endpoint_id") }
        m["reasoning_effort"] = cfg.reasoningEffort.rawValue
        m["quota_failover_enabled"] = cfg.quotaFailoverEnabled
        m["updated_at_epoch_ms"] = cfg.updatedAtEpochMs

        let slots = NSMutableDictionary(dictionary: sub(m, "scenario_slots"))
        for k in ["daily_thinking", "realtime_live", "fast_translate", "vision_gui", "privacy_local"] {
            if let v = cfg.scenarioSlots[k] { slots[k] = v } else { slots.removeObject(forKey: k) }
        }
        m["scenario_slots"] = slots

        let budget = NSMutableDictionary(dictionary: sub(m, "budget"))
        budget["enabled"] = cfg.budgetEnabled; budget["auto_degrade_to_local"] = cfg.budgetAutoDegradeToLocal
        put(budget, "daily_usd_cap", cfg.budgetDailyUsdCap)
        m["budget"] = budget

        let existingById = Dictionary(uniqueKeysWithValues: arr(m, "endpoints").compactMap { e in str(e, "id").map { ($0, e) } })
        m["endpoints"] = cfg.endpoints.map { ep -> NSMutableDictionary in
            let obj = existingById[ep.id].map { NSMutableDictionary(dictionary: $0) } ?? NSMutableDictionary()
            obj["id"] = ep.id; obj["display_name"] = ep.displayName; obj["kind"] = ep.effectiveKind.rawValue
            obj["provider"] = ep.provider; obj["enabled"] = ep.enabled; obj["installed"] = ep.installed
            obj["logged_in"] = ep.loggedIn; obj["network_route"] = ep.networkRoute.rawValue
            if let bid = ep.brandIconId { obj["brand_icon_id"] = bid } else { obj.removeObject(forKey: "brand_icon_id") }
            if let url = ep.baseUrl, !url.isEmpty { obj["base_url"] = url } else { obj.removeObject(forKey: "base_url") }
            if let sel = ep.selectedModelId, !sel.isEmpty { obj["selected_model_id"] = sel } else { obj.removeObject(forKey: "selected_model_id") }
            if ep.effectiveKind == .externalAgent { obj["external_guardrail"] = ep.externalGuardrail.rawValue }
            obj["capabilities"] = ep.capabilities

            let prevModels = Dictionary(uniqueKeysWithValues: arr(obj, "models").compactMap { mo in str(mo, "id").map { ($0, mo) } })
            obj["models"] = ep.models.map { mod -> NSMutableDictionary in
                let mo = prevModels[mod.id].map { NSMutableDictionary(dictionary: $0) } ?? NSMutableDictionary()
                mo["id"] = mod.id; mo["display_name"] = mod.displayName
                mo["capabilities"] = mod.capabilities; mo["supports_reasoning"] = mod.supportsReasoning
                mo["deprecated"] = mod.deprecated
                if let rep = mod.suggestedReplacement { mo["suggested_replacement"] = rep } else { mo.removeObject(forKey: "suggested_replacement") }
                if mod.benchStatus != nil || mod.ttftMs != nil || mod.tokPerSec != nil {
                    let b = NSMutableDictionary(dictionary: sub(mo, "benchmark"))
                    put(b, "status", mod.benchStatus)
                    if let ttft = mod.ttftMs { b["ttft_ms"] = ttft } else { b.removeObject(forKey: "ttft_ms") }
                    if let tps = mod.tokPerSec { b["tok_per_sec"] = tps } else { b.removeObject(forKey: "tok_per_sec") }
                    mo["benchmark"] = b
                } else {
                    mo.removeObject(forKey: "benchmark")
                }
                return mo
            }

            let prevSlots = Dictionary(uniqueKeysWithValues: arr(obj, "account_slots").compactMap { s in str(s, "slot_id").map { ($0, s) } })
            obj["account_slots"] = ep.accountSlots.map { sl -> NSMutableDictionary in
                let so = prevSlots[sl.slotId].map { NSMutableDictionary(dictionary: $0) } ?? NSMutableDictionary()
                so["slot_id"] = sl.slotId; so["label"] = sl.label
                if let vref = sl.vaultKeyRef { so["vault_key_ref"] = vref } else { so.removeObject(forKey: "vault_key_ref") }
                let st = NSMutableDictionary(dictionary: sub(so, "status"))
                st["state"] = sl.state
                if let until = sl.cooldownUntilMs { st["until_epoch_ms"] = until } else { st.removeObject(forKey: "until_epoch_ms") }
                so["status"] = st
                return so
            }
            return obj
        }
        stripPlaintextSecretsObj(m)
        if let converted = m as? [String: Any] { root = converted }
    }

    private static func stripPlaintextSecretsObj(_ m: NSMutableDictionary) {
        for k in ["api_key", "apiKey", "secret", "token", "password", "raw_key"] { m.removeObject(forKey: k) }
        for case let k as String in Array(m.allKeys) {
            if let s = m[k] as? NSDictionary {
                let copy = NSMutableDictionary(dictionary: s); stripPlaintextSecretsObj(copy); m[k] = copy
            } else if let list = m[k] as? [NSDictionary] {
                m[k] = list.map { item -> NSMutableDictionary in
                    let copy = NSMutableDictionary(dictionary: item); stripPlaintextSecretsObj(copy); return copy
                }
            }
        }
    }
}
