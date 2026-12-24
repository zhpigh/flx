// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Thin `brain.*` UDS RPC forwarder + lossless `brains.json` dictionary codec.
public extension FlxRpcTransport {
    @inline(__always)
    func callBrainRpc(_ method: String, extra: [String: JSONValue] = [:], locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallActor(self, method, extra, actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }
}

internal enum SovereignBrainCodec {
    @inline(never) private static func str(_ d: NSDictionary, _ k: String) -> String? { d.object(forKey: k as NSString) as? String }
    @inline(never) private static func strArr(_ d: NSDictionary, _ k: String) -> [String] { (d.object(forKey: k as NSString) as? [String]) ?? [] }
    @inline(never) private static func bool(_ d: NSDictionary, _ k: String, _ def: Bool = false) -> Bool { (d.object(forKey: k as NSString) as? NSNumber)?.boolValue ?? def }
    @inline(never) private static func int64(_ d: NSDictionary, _ k: String, _ def: Int64 = 0) -> Int64 { (d.object(forKey: k as NSString) as? NSNumber)?.int64Value ?? def }
    @inline(never) private static func dbl(_ d: NSDictionary, _ k: String) -> Double? { (d.object(forKey: k as NSString) as? NSNumber)?.doubleValue }
    @inline(never) private static func sub(_ d: NSDictionary, _ k: String) -> NSDictionary { (d.object(forKey: k as NSString) as? NSDictionary) ?? NSDictionary() }
    @inline(never) private static func arr(_ d: NSDictionary, _ k: String) -> [NSDictionary] { (d.object(forKey: k as NSString) as? [NSDictionary]) ?? [] }
    @inline(never) private static func set(_ d: NSMutableDictionary, _ k: String, _ v: Any) { d.setObject(v, forKey: k as NSString) }
    @inline(never) private static func put(_ d: NSMutableDictionary, _ k: String, _ v: Any?) { if let v { d.setObject(v, forKey: k as NSString) } }
    @inline(never) private static func setOrDel(_ d: NSMutableDictionary, _ k: String, _ v: Any?) {
        if let v { d.setObject(v, forKey: k as NSString) } else { d.removeObject(forKey: k as NSString) }
    }
    @inline(never) private static func setNonEmptyOrDel(_ d: NSMutableDictionary, _ k: String, _ v: String?) {
        if let v, !v.isEmpty { d.setObject(v, forKey: k as NSString) } else { d.removeObject(forKey: k as NSString) }
    }
    @inline(never) private static func indexBy(_ list: [NSDictionary], _ k: String) -> [String: NSDictionary] {
        var out: [String: NSDictionary] = [:]
        for item in list { if let id = str(item, k) { out[id] = item } }
        return out
    }
    @inline(never) private static func cloneOrNew(_ map: [String: NSDictionary], _ id: String) -> NSMutableDictionary {
        map[id].map { NSMutableDictionary(dictionary: $0) } ?? NSMutableDictionary()
    }

    @inline(never)
    static func parseConfig(_ dict: [String: Any]) -> SovereignBrainConfig {
        let d = dict as NSDictionary
        let budget = sub(d, "budget")
        let endpoints: [BrainEndpointEntry] = arr(d, "endpoints").compactMap { ep in
            guard let id = str(ep, "id"), !id.isEmpty else { return nil }
            let models: [BrainModelEntry] = arr(ep, "models").compactMap { m in
                guard let mid = str(m, "id"), !mid.isEmpty else { return nil }
                let b = sub(m, "benchmark")
                return BrainModelEntry(
                    id: mid, displayName: str(m, "display_name") ?? mid, capabilities: strArr(m, "capabilities"),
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
                    cooldownUntilMs: (stObj.object(forKey: "until_epoch_ms" as NSString) as? NSNumber)?.int64Value,
                    vaultKeyRef: str(s, "vault_key_ref")
                )
            }
            return BrainEndpointEntry(
                id: id, displayName: str(ep, "display_name") ?? id,
                kind: BrainEndpointKind(rawValue: str(ep, "kind") ?? "") ?? .localTool,
                provider: str(ep, "provider") ?? id, brandIconId: str(ep, "brand_icon_id"),
                enabled: bool(ep, "enabled", true), baseUrl: str(ep, "base_url"),
                selectedModelId: str(ep, "selected_model_id"), models: models,
                capabilities: strArr(ep, "capabilities"), accountSlots: accSlots,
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

    @inline(never)
    static func mergeConfig(_ cfg: SovereignBrainConfig, into root: inout [String: Any]) {
        let m = NSMutableDictionary(dictionary: root)
        set(m, "schema", cfg.schema); set(m, "revision", cfg.revision)
        setOrDel(m, "primary_endpoint_id", cfg.primaryEndpointId)
        set(m, "reasoning_effort", cfg.reasoningEffort.rawValue)
        set(m, "quota_failover_enabled", cfg.quotaFailoverEnabled)
        set(m, "updated_at_epoch_ms", cfg.updatedAtEpochMs)

        let slots = NSMutableDictionary(dictionary: sub(m, "scenario_slots"))
        for k in ["daily_thinking", "realtime_live", "fast_translate", "vision_gui", "privacy_local"] {
            setOrDel(slots, k, cfg.scenarioSlots[k])
        }
        set(m, "scenario_slots", slots)

        let budget = NSMutableDictionary(dictionary: sub(m, "budget"))
        set(budget, "enabled", cfg.budgetEnabled); set(budget, "auto_degrade_to_local", cfg.budgetAutoDegradeToLocal)
        put(budget, "daily_usd_cap", cfg.budgetDailyUsdCap)
        set(m, "budget", budget)

        let existingById = indexBy(arr(m, "endpoints"), "id")
        set(m, "endpoints", cfg.endpoints.map { mergeEndpoint($0, existingById: existingById) })
        stripPlaintextSecretsObj(m)
        if let converted = m as? [String: Any] { root = converted }
    }

    @inline(never)
    private static func mergeEndpoint(_ ep: BrainEndpointEntry, existingById: [String: NSDictionary]) -> NSMutableDictionary {
        let obj = cloneOrNew(existingById, ep.id)
        set(obj, "id", ep.id); set(obj, "display_name", ep.displayName); set(obj, "kind", ep.effectiveKind.rawValue)
        set(obj, "provider", ep.provider); set(obj, "enabled", ep.enabled); set(obj, "installed", ep.installed)
        set(obj, "logged_in", ep.loggedIn); set(obj, "network_route", ep.networkRoute.rawValue)
        setOrDel(obj, "brand_icon_id", ep.brandIconId)
        setNonEmptyOrDel(obj, "base_url", ep.baseUrl)
        setNonEmptyOrDel(obj, "selected_model_id", ep.selectedModelId)
        if ep.effectiveKind == .externalAgent { set(obj, "external_guardrail", ep.externalGuardrail.rawValue) }
        set(obj, "capabilities", ep.capabilities)

        let prevModels = indexBy(arr(obj, "models"), "id")
        set(obj, "models", ep.models.map { mod -> NSMutableDictionary in
            let mo = cloneOrNew(prevModels, mod.id)
            set(mo, "id", mod.id); set(mo, "display_name", mod.displayName)
            set(mo, "capabilities", mod.capabilities); set(mo, "supports_reasoning", mod.supportsReasoning)
            set(mo, "deprecated", mod.deprecated)
            setOrDel(mo, "suggested_replacement", mod.suggestedReplacement)
            if mod.benchStatus != nil || mod.ttftMs != nil || mod.tokPerSec != nil {
                let b = NSMutableDictionary(dictionary: sub(mo, "benchmark"))
                put(b, "status", mod.benchStatus); setOrDel(b, "ttft_ms", mod.ttftMs); setOrDel(b, "tok_per_sec", mod.tokPerSec)
                set(mo, "benchmark", b)
            } else {
                mo.removeObject(forKey: "benchmark" as NSString)
            }
            return mo
        })

        let prevSlots = indexBy(arr(obj, "account_slots"), "slot_id")
        set(obj, "account_slots", ep.accountSlots.map { sl -> NSMutableDictionary in
            let so = cloneOrNew(prevSlots, sl.slotId)
            set(so, "slot_id", sl.slotId); set(so, "label", sl.label)
            setOrDel(so, "vault_key_ref", sl.vaultKeyRef)
            let st = NSMutableDictionary(dictionary: sub(so, "status"))
            set(st, "state", sl.state); setOrDel(st, "until_epoch_ms", sl.cooldownUntilMs)
            set(so, "status", st)
            return so
        })
        return obj
    }

    private static func stripPlaintextSecretsObj(_ m: NSMutableDictionary) {
        for k in ["api_key", "apiKey", "secret", "token", "password", "raw_key"] { m.removeObject(forKey: k as NSString) }
        for case let k as String in Array(m.allKeys) {
            if let s = m.object(forKey: k as NSString) as? NSDictionary {
                let copy = NSMutableDictionary(dictionary: s); stripPlaintextSecretsObj(copy); set(m, k, copy)
            } else if let list = m.object(forKey: k as NSString) as? [NSDictionary] {
                set(m, k, list.map { item -> NSMutableDictionary in
                    let copy = NSMutableDictionary(dictionary: item); stripPlaintextSecretsObj(copy); return copy
                })
            }
        }
    }
}
