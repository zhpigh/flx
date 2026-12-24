// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 2 V1 JSON-RPC 2.0 wrappers matching the Wave 2 Coordination Contract:
/// - `sub.fetch` / `sub.refresh` with `fetch_via` and `user_agent`
/// - `nodes.upsert` with `dialer_proxy`
/// - `ruleset.{list,upsert,remove,refresh}`
/// - `backup.{export,import}`
/// - `mesh.{device_update,subnet_set,relay_list,relay_set}`
/// - `open_access.{status,set,acl_set}`
public extension FlxRpcTransport {
    @inline(__always)
    func subFetchV1(
        url: String,
        group: String? = nil,
        fetchVia: SubFetchVia = .auto,
        userAgent: SubUserAgent = .flx,
        timeoutSecs: UInt64 = 15,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "url": .string(url),
            "timeout_secs": .int(Int64(timeoutSecs)),
            "fetch_via": .string(fetchVia.rawValue),
            "user_agent": .string(userAgent.rawValue)
        ]
        if let group, !_flxTrim(group).isEmpty { extra["group"] = .string(group) }
        return await _flxCallTrusted(self, "sub.fetch", extra, reason: "v1 sub fetch", locale: locale)
    }

    @inline(__always)
    func subRefreshV1(
        group: String,
        fetchVia: SubFetchVia? = nil,
        userAgent: SubUserAgent? = nil,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = ["group": .string(group)]
        if let fetchVia { extra["fetch_via"] = .string(fetchVia.rawValue) }
        if let userAgent { extra["user_agent"] = .string(userAgent.rawValue) }
        return await _flxCallTrusted(self, "sub.refresh", extra, reason: "v1 sub refresh", locale: locale)
    }

    @inline(__always)
    func upsertNodeV1(draft: NodeEditDraft, locale: String? = nil) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "name": .string(_flxTrim(draft.name)),
            "protocol": .string(_flxTrimLow(draft.protocolName)),
            "server": .string(_flxTrim(draft.server)),
            "port": .int(Int64(UInt16(_flxTrim(draft.port)) ?? 443))
        ]
        if !_flxTrim(draft.credential).isEmpty { extra["credential_ref"] = .string(_flxTrim(draft.credential)) }
        var transportOpts: [String: JSONValue] = [:]
        if !_flxTrim(draft.sni).isEmpty { transportOpts["sni"] = .string(_flxTrim(draft.sni)) }
        if !_flxTrim(draft.transport).isEmpty { transportOpts["transport"] = .string(_flxTrim(draft.transport)) }
        if !transportOpts.isEmpty { extra["transport_options"] = .object(transportOpts) }
        if !_flxTrim(draft.dialerProxy).isEmpty { extra["dialer_proxy"] = .string(_flxTrim(draft.dialerProxy)) }
        return await _flxCallTrusted(self, "nodes.upsert", extra, reason: "v1 node upsert", locale: locale)
    }

    @inline(__always)
    func rulesetList(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "ruleset.list", locale: locale)
    }

    @inline(__always)
    func rulesetUpsert(id: String? = nil, name: String, url: String, format: String = "mrs", locale: String? = nil) async -> ResponseEnvelope {
        var extra: [String: JSONValue] = [
            "name": .string(_flxTrim(name)),
            "url": .string(_flxTrim(url)),
            "format": .string(format)
        ]
        if let id, !id.isEmpty { extra["id"] = .string(id) }
        return await _flxCallTrusted(self, "ruleset.upsert", extra, reason: "v1 ruleset upsert", locale: locale)
    }

    @inline(__always)
    func rulesetRemove(id: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "ruleset.remove", ["id": .string(id)], reason: "v1 ruleset remove", locale: locale)
    }

    @inline(__always)
    func rulesetRefresh(id: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "ruleset.refresh", ["id": .string(id)], reason: "v1 ruleset refresh", locale: locale)
    }

    @inline(__always)
    func backupExport(path: String, passphrase: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "backup.export", [
            "path": .string(path),
            "passphrase": .string(passphrase)
        ], reason: "v1 encrypted backup export", locale: locale)
    }

    @inline(__always)
    func backupImport(path: String, passphrase: String, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "backup.import", [
            "path": .string(path),
            "passphrase": .string(passphrase)
        ], reason: "v1 encrypted backup import", locale: locale)
    }

    @inline(__always)
    func meshDeviceUpdate(draft: MeshDeviceEditDraft, locale: String? = nil) async -> ResponseEnvelope {
        let routes = draft.subnetEnabled
            ? draft.subnetRoutes.split(whereSeparator: { $0 == "," || $0 == "，" || $0.isWhitespace }).map(String.init).filter { !$0.isEmpty }
            : []
        var ipsObj: [String: JSONValue] = [:]
        for (k, v) in draft.lanIps { ipsObj[k] = .string(v) }
        let extra: [String: JSONValue] = [
            "id": .string(draft.isSelf ? "self" : draft.deviceId),
            "name": .string(_flxTrim(draft.name)),
            "circles": .array(draft.circles.map(JSONValue.string)),
            "lan_ips": .object(ipsObj),
            "allow_exit_node": .bool(draft.allowExitNode),
            "share_local_subnet": .bool(draft.subnetEnabled),
            "subnet_cidrs": .array(routes.map(JSONValue.string)),
            "shields_up": .bool(draft.shieldsUp)
        ]
        return await _flxCallTrusted(self, "mesh.device_update", extra, reason: "v1 mesh device update", locale: locale)
    }

    @inline(__always)
    func meshSubnetSet(routes: [String], enabled: Bool, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "mesh.subnet_set", [
            "share_local_subnet": .bool(enabled),
            "cidrs": .array(routes.map(JSONValue.string))
        ], reason: "v1 mesh subnet set", locale: locale)
    }

    @inline(__always)
    func meshRelayList(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "mesh.relay_list", locale: locale)
    }

    @inline(__always)
    func meshRelaySet(url: String, locale: String? = nil) async -> ResponseEnvelope {
        let trimmed = _flxTrim(url)
        let extra: [String: JSONValue] = trimmed.isEmpty ? ["clear": .bool(true)] : ["url": .string(trimmed)]
        return await _flxCallTrusted(self, "mesh.relay_set", extra, reason: "v1 custom relay set", locale: locale)
    }

    @inline(__always)
    func openAccessStatus(locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallEmpty(self, "open_access.status", locale: locale)
    }

    @inline(__always)
    func openAccessSet(
        stdioEnabled: Bool,
        httpEnabled: Bool,
        httpPort: Int,
        httpLanCircles: [String],
        timeoutSec: Int,
        globalPerm: OpenAccessPermLevel,
        locale: String? = nil
    ) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "open_access.set", [
            "stdio_enabled": .bool(stdioEnabled),
            "http_enabled": .bool(httpEnabled),
            "http_port": .int(Int64(httpPort)),
            "http_lan_circles": .array(httpLanCircles.map(JSONValue.string)),
            "timeout_sec": .int(Int64(timeoutSec)),
            "global_policy": .string(globalPerm.rawValue)
        ], reason: "v1 open access config", locale: locale)
    }

    @inline(__always)
    func openAccessAclSet(capabilityId: String, enabled: Bool, locale: String? = nil) async -> ResponseEnvelope {
        await _flxCallTrusted(self, "open_access.acl_set", [
            "capability": .string(capabilityId),
            "enabled": .bool(enabled)
        ], reason: "v1 open access acl toggle", locale: locale)
    }
}
