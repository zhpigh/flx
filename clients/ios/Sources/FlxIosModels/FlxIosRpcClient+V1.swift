// SPDX-License-Identifier: Apache-2.0

import Foundation

/// V1 RPC builders aligned with Slice A & B contract:
/// `ruleset.*`, `backup.*`, `config.reset`, `sub.fetch/refresh` (`fetch_via` + `user_agent`),
/// `mesh.device_update` (`shields_up`, `allow_exit_node`, `subnet_routes`),
/// `mesh.subnet_*`, `mesh.relay_*`, and `open_access.*`.
public extension FlxIosRpcBuilder {
    private static func v1Human(_ extra: [String: Any] = [:]) -> [String: Any] {
        var base: [String: Any] = [
            "actor_kind": "human",
            "actor_id": "ios-app",
            "trust": "trusted_user"
        ]
        for (k, v) in extra { base[k] = v }
        return base
    }

    // MARK: - Rule DB & Remote Rule-Sets CRUD

    static func rulesetList(locale: String? = nil) -> String {
        requestJson(method: "ruleset.list", params: v1Human(), locale: locale)
    }

    static func rulesetUpsert(_ rs: FlxRemoteRuleSet, locale: String? = nil) -> String {
        requestJson(
            method: "ruleset.upsert",
            params: v1Human([
                "id": rs.id,
                "name": rs.name,
                "url": rs.url,
                "format": rs.format
            ]),
            locale: locale
        )
    }

    static func rulesetRemove(id: String, locale: String? = nil) -> String {
        requestJson(method: "ruleset.remove", params: v1Human(["id": id]), locale: locale)
    }

    static func rulesetRefresh(id: String? = nil, locale: String? = nil) -> String {
        var extra: [String: Any] = [:]
        if let id, !id.isEmpty { extra["id"] = id }
        return requestJson(method: "ruleset.refresh", params: v1Human(extra), locale: locale)
    }

    static func geositeUpdate(sourceUrl: String, locale: String? = nil) -> String {
        requestJson(
            method: "rules.geosite_update",
            params: v1Human(["url": sourceUrl]),
            locale: locale
        )
    }

    // MARK: - Subscription Fetch Options (fetch_via & user_agent)

    static func subFetch(
        url: String,
        name: String,
        fetchVia: FlxSubFetchVia = .auto,
        userAgent: FlxSubUserAgent = .flx,
        locale: String? = nil
    ) -> String {
        requestJson(
            method: "sub.fetch",
            params: v1Human([
                "url": url,
                "group": name,
                "fetch_via": fetchVia.rawValue,
                "user_agent": userAgent.rawValue
            ]),
            locale: locale
        )
    }

    static func subRefresh(
        subId: String,
        fetchVia: FlxSubFetchVia = .auto,
        userAgent: FlxSubUserAgent = .flx,
        locale: String? = nil
    ) -> String {
        requestJson(
            method: "sub.refresh",
            params: v1Human([
                "group": subId,
                "fetch_via": fetchVia.rawValue,
                "user_agent": userAgent.rawValue
            ]),
            locale: locale
        )
    }

    // MARK: - Mesh Self-Device Stealth Mode, Exit Node, Subnet Router & Relay

    static func meshDeviceUpdate(_ cfg: FlxMeshSelfDeviceConfig, locale: String? = nil) -> String {
        requestJson(
            method: "mesh.device_update",
            params: v1Human([
                "id": "self",
                "name": cfg.deviceName,
                "shields_up": cfg.shieldsUp,
                "allow_exit_node": cfg.allowExitNode,
                "share_local_subnet": cfg.subnetSharingEnabled,
                "subnet_cidrs": cfg.subnetSharingEnabled ? cfg.subnetRoutes : [],
                "circles": cfg.circleIds,
                "lan_ips": cfg.lanIps
            ]),
            locale: locale
        )
    }

    static func meshSubnetSet(routes: [String], enabled: Bool, locale: String? = nil) -> String {
        requestJson(
            method: "mesh.subnet_set",
            params: v1Human(["cidrs": routes, "share_local_subnet": enabled]),
            locale: locale
        )
    }

    static func meshSubnetList(locale: String? = nil) -> String {
        requestJson(method: "mesh.subnet_list", params: v1Human(), locale: locale)
    }

    static func meshSubnetApprove(peerId: String, route: String, approve: Bool, locale: String? = nil) -> String {
        requestJson(
            method: "mesh.subnet_approve",
            params: v1Human(["peer_id": peerId, "cidr": route, "approve": approve]),
            locale: locale
        )
    }

    static func meshRelayList(locale: String? = nil) -> String {
        requestJson(method: "mesh.relay_list", params: v1Human(), locale: locale)
    }

    static func meshRelaySet(relayUrl: String, locale: String? = nil) -> String {
        let trimmed = relayUrl.trimmingCharacters(in: .whitespacesAndNewlines)
        let extra: [String: Any] = trimmed.isEmpty ? ["clear": true] : ["url": trimmed]
        return requestJson(
            method: "mesh.relay_set",
            params: v1Human(extra),
            locale: locale
        )
    }

    static func meshNearbyDiscover(scanMs: Int = 280, targets: [String] = [], locale: String? = nil) -> String {
        var extra: [String: Any] = ["scan_ms": scanMs]
        if !targets.isEmpty { extra["targets"] = targets }
        return requestJson(
            method: "mesh.nearby_discover",
            params: v1Human(extra),
            locale: locale
        )
    }

    static func meshSasCode(peerPubkeyHex: String? = nil, peerId: String? = nil, locale: String? = nil) -> String {
        var extra: [String: Any] = [:]
        if let peerPubkeyHex, !peerPubkeyHex.isEmpty { extra["peer_pubkey_hex"] = peerPubkeyHex }
        if let peerId, !peerId.isEmpty { extra["peer_id"] = peerId }
        return requestJson(
            method: "mesh.sas_code",
            params: v1Human(extra),
            locale: locale
        )
    }

    // MARK: - Local Encrypted Backup (.flxbackup) & Reset Preferences

    static func backupExport(passphrase: String, outputPath: String, locale: String? = nil) -> String {
        requestJson(
            method: "backup.export",
            params: v1Human([
                "passphrase": passphrase,
                "path": outputPath
            ]),
            locale: locale
        )
    }

    static func backupImport(passphrase: String, inputPath: String, locale: String? = nil) -> String {
        requestJson(
            method: "backup.import",
            params: v1Human([
                "passphrase": passphrase,
                "path": inputPath
            ]),
            locale: locale
        )
    }

    static func configReset(locale: String? = nil) -> String {
        requestJson(method: "config.reset", params: v1Human(), locale: locale)
    }

    // MARK: - Open Access (Mobile HTTP-only + Per-LAN Circle Whitelist)

    static func openAccessStatus(locale: String? = nil) -> String {
        requestJson(method: "open_access.status", params: v1Human(), locale: locale)
    }

    static func openAccessSet(_ cfg: FlxOpenAccessMobileConfig, locale: String? = nil) -> String {
        requestJson(
            method: "open_access.set",
            params: v1Human([
                "stdio_enabled": false,
                "http_enabled": cfg.httpEnabled,
                "http_port": cfg.httpPort,
                "timeout_sec": cfg.timeoutSec,
                "http_lan_circles": cfg.httpLanCircles
            ]),
            locale: locale
        )
    }
}
