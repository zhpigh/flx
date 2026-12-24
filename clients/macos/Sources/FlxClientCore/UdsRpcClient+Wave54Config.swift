// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 54A `config.*` UDS RPC wrappers strictly matching `crates/flx-daemon/src/handlers_wave54_config.rs`.
public extension FlxRpcTransport {
    @inline(__always)
    func configSchema(
        query: String? = nil,
        kind: String? = nil,
        limit: Int? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var params: [String: JSONValue] = [:]
        if let q = query, !_flxTrim(q).isEmpty { params["query"] = .string(_flxTrim(q)) }
        if let k = kind, !_flxTrim(k).isEmpty { params["kind"] = .string(_flxTrim(k)) }
        if let l = limit { params["limit"] = .int(Int64(l)) }
        return await _flxCall(self, "config.schema", .object(params), locale: locale)
    }

    @inline(__always)
    func configGet(key: String? = nil, locale: String? = nil) async -> ResponseEnvelope {
        var params: [String: JSONValue] = [:]
        if let k = key, !_flxTrim(k).isEmpty { params["key"] = .string(_flxTrim(k)) }
        return await _flxCall(self, "config.get", .object(params), locale: locale)
    }

    @inline(__always)
    func configPreview(ops: [IcebergConfigOp], locale: String? = nil) async -> ResponseEnvelope {
        let params: [String: JSONValue] = ["ops": .array(ops.map(\.jsonValue))]
        return await _flxCall(self, "config.preview", .object(params), locale: locale)
    }

    @inline(__always)
    func configOverrides(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCall(self, "config.overrides", .object([:]), locale: locale)
    }

    /// Note: omits `actor_kind` when `actorKind == nil` so `parse_audit_filter` does not restrict to `"human"`.
    @inline(__always)
    func configAudit(
        limit: Int = 100,
        actorKind: IcebergActorKind? = nil,
        riskMin: IcebergRiskLevel? = nil,
        status: IcebergAuditStatus? = nil,
        keyword: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var params: [String: JSONValue] = ["limit": .int(Int64(limit))]
        if let actorKind { params["actor_kind"] = .string(actorKind.rawValue) }
        if let riskMin { params["risk_min"] = .string(riskMin.rawValue) }
        if let status { params["status"] = .string(status.rawValue) }
        if let kw = keyword, !_flxTrim(kw).isEmpty { params["keyword"] = .string(_flxTrim(kw)) }
        return await _flxCall(self, "config.audit", .object(params), locale: locale)
    }

    @inline(__always)
    func configIssueToken(
        opsHash: String,
        risk: IcebergRiskLevel,
        ttlSec: UInt64 = 60,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        let extra: [String: JSONValue] = [
            "ops_hash": .string(opsHash),
            "risk": .string(risk.rawValue),
            "ttl_sec": .int(Int64(ttlSec))
        ]
        return await _flxCallActor(self, "config.issue_token", extra, actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }

    @inline(__always)
    func configSet(
        key: String,
        value: JSONValue,
        reason: String = "macos ui setting update",
        ttlSec: UInt64? = nil,
        confirmToken: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await configSetOps(ops: [.set(key, value: value)], reason: reason, ttlSec: ttlSec, confirmToken: confirmToken, locale: locale)
    }

    @inline(__always)
    func configSetOps(
        ops: [IcebergConfigOp],
        reason: String = "macos ui setting update",
        ttlSec: UInt64? = nil,
        confirmToken: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["ops": .array(ops.map(\.jsonValue))]
        if let ttlSec { extra["ttl_sec"] = .int(Int64(ttlSec)) }
        if let tok = confirmToken, !_flxTrim(tok).isEmpty { extra["confirm_token"] = .string(_flxTrim(tok)) }
        return await _flxCallActor(self, "config.set", extra, actorKind: "human", actorId: "macos", trust: "trusted_user", reason: reason, locale: locale)
    }

    @inline(__always)
    func configReset(
        key: String? = nil,
        keys: [String]? = nil,
        reason: String = "macos ui reset",
        confirmToken: String? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [:]
        if let key, !_flxTrim(key).isEmpty { extra["key"] = .string(_flxTrim(key)) }
        else if let keys, !keys.isEmpty { extra["keys"] = .array(keys.map(JSONValue.string)) }
        if let tok = confirmToken, !_flxTrim(tok).isEmpty { extra["confirm_token"] = .string(_flxTrim(tok)) }
        return await _flxCallActor(self, "config.reset", extra, actorKind: "human", actorId: "macos", trust: "trusted_user", reason: reason, locale: locale)
    }

    @inline(__always)
    func configConfirm(txId: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallActor(self, "config.confirm", ["tx_id": .string(txId)], actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }

    @inline(__always)
    func configUndo(txId: String, confirmToken: String? = nil, locale: String? = nil) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["tx_id": .string(txId)]
        if let tok = confirmToken, !_flxTrim(tok).isEmpty { extra["confirm_token"] = .string(_flxTrim(tok)) }
        return await _flxCallActor(self, "config.undo", extra, actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }

    @inline(__always)
    func configRollback(txId: String, confirmToken: String? = nil, locale: String? = nil) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["tx_id": .string(txId)]
        if let tok = confirmToken, !_flxTrim(tok).isEmpty { extra["confirm_token"] = .string(_flxTrim(tok)) }
        return await _flxCallActor(self, "config.rollback", extra, actorKind: "human", actorId: "macos", trust: "trusted_user", locale: locale)
    }
}
