// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Typed JSON-RPC 2.0 control-plane method wrappers matching `crates/flx-daemon/src/handlers*.rs`.
public extension UdsRpcClient {
    func status(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "status", params: .object([:]), locale: locale)
    }

    func listNodes(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "nodes.list", params: .object([:]), locale: locale)
    }

    func selectNode(
        outbound: String,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos node select",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "node.select",
            params: .object([
                "outbound": .string(outbound),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func setMode(
        _ mode: RoutingMode,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos mode switch",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "mode.set",
            params: .object([
                "mode": .string(mode.rawValue),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func confirmTransaction(
        txId: String,
        actorKind: String = "human",
        actorId: String = "macos",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "tx.confirm",
            params: .object([
                "tx_id": .string(txId),
                "actor_kind": .string(actorKind),
                "actor_id": .string(actorId)
            ]),
            locale: locale
        )
    }

    func rollback(
        snapshotId: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos rollback",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "reason": .string(reason)
        ]
        if let snapshotId {
            payload["snapshot_id"] = .string(snapshotId)
        }
        return await call(method: "rollback", params: .object(payload), locale: locale)
    }

    func diagnose(
        url: String,
        timeoutMs: UInt64 = 2000,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "diagnose",
            params: .object([
                "url": .string(url),
                "timeout_ms": .int(Int64(timeoutMs))
            ]),
            locale: locale
        )
    }

    func listLeases(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "lease.list", params: .object([:]), locale: locale)
    }

    func humanPreempt(
        actorId: String = "macos-owner",
        reason: String = "human preempt from macOS app",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await call(
            method: "human.preempt",
            params: .object([
                "actor_id": .string(actorId),
                "reason": .string(reason)
            ]),
            locale: locale
        )
    }

    func listIsolatedProxies(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "isolated_proxy.list", params: .object([:]), locale: locale)
    }

    func setPreferences(
        theme: ThemePreference? = nil,
        localePref: String? = nil,
        actorKind: String = "human",
        actorId: String = "macos",
        reason: String = "macos preferences update",
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var payload: [String: JSONValue] = [
            "actor_kind": .string(actorKind),
            "actor_id": .string(actorId),
            "reason": .string(reason)
        ]
        if let theme {
            payload["theme"] = .string(theme.rawValue)
        }
        if let localePref {
            payload["locale"] = .string(localePref)
        }
        return await call(method: "preferences.set", params: .object(payload), locale: locale)
    }

    func listAudit(locale: String? = nil) async -> ResponseEnvelope {
        await call(method: "audit.list", params: .object([:]), locale: locale)
    }
}
