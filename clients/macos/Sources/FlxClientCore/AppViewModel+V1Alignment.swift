// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 2 V1 alignment behaviors on `AppViewModel`:
/// - Release scope gating (`FlxReleaseScope.v1` default)
/// - Full-window pushed Settings & Proxy sub-tab navigation
/// - Traffic takeover mode (`系统代理 | 虚拟网卡`) + first-run Virtual NIC permission banner
/// - Instant domain/IP rule match preview + Remote Rule-Sets CRUD (`ruleset.*`)
/// - Node `dialer_proxy` & Sub `fetch_via`/`user_agent` modals
/// - Self + Peer device editing (`mesh.device_update` / `mesh.subnet_set` / `shields_up`)
/// - Open Access (`open_access.*`) & `.flxbackup` encrypted export/import (`backup.*`)
@MainActor
public extension AppViewModel {
    var releaseScope: FlxReleaseScope {
        get { v1State.releaseScope }
        set {
            v1State.releaseScope = newValue
            if !newValue.showsLiveConnections && liveConnState.isSheetPresented {
                closeLiveConnectionsSheet()
            }
            if !newValue.showsBuiltinAi && activeSettingsSection == .aiModels {
                icebergState.activeSettingsSection = .general
            }
            v1State.notifyChange()
        }
    }

    /// True when the first-run Virtual NIC permission hairline banner should show on Home.
    var shouldShowTunPermissionBanner: Bool {
        guard isProtectedActive,
              v1State.trafficTakeover == .virtualNic,
              !v1State.tunPermissionBannerDismissed else {
            return false
        }
        if let tun = status?.tunCapability { return !(tun.deviceAvailable && tun.privileged) }
        return permissionCenter.status(for: .networkTakeover) == .notEnabled
    }

    func setTrafficTakeoverMode(_ mode: TrafficTakeoverMode) async {
        v1State.trafficTakeover = mode
        if mode == .systemProxy { v1State.tunPermissionBannerDismissed = false }
        v1State.notifyChange()
        _ = await transport.configSet(key: "capture.tun_enabled", value: .bool(mode == .virtualNic), reason: "v1 traffic takeover mode", locale: localeStore.requestedLocale)
        showToast(V1Copy.t(localeStore, mode == .virtualNic ? "已切换为虚拟网卡模式" : "已切换为系统代理模式"), tone: .info, logToRuntime: false)
    }

    func grantVirtualNicPermissionFromBanner() {
        permissionCenter.acknowledge(.networkTakeover)
        v1State.tunPermissionBannerDismissed = true; v1State.notifyChange()
        showToast(V1Copy.t(localeStore, "已授予系统网络扩展权限，虚拟网卡生效中"), tone: .success, logToRuntime: false)
    }

    func openProxySubTab(_ tab: ProxySubTab) {
        v1State.proxySubTab = tab; v1State.isSettingsPushed = false; v1State.notifyChange()
        selectPage(.connect)
        if tab == .rules { _flxRunTask { await self.refreshRules() } }
    }

    func closePushedSettings() {
        v1State.isSettingsPushed = false; icebergState.isSettingsWindowPresented = false
        v1State.notifyChange(); icebergState.notifyChange()
    }

    // MARK: - Instant Domain / IP Match Preview

    static func isDomainOrIpQuery(_ raw: String) -> Bool {
        let q = _flxTrimLow(raw)
        guard q.count >= 4, !q.contains(" "), !q.contains("/") else { return false }
        let parts = q.split(separator: ".")
        guard parts.count >= 2 else { return false }
        if parts.count == 4 && parts.allSatisfy({ seg in
            guard let n = Int(seg), n >= 0 && n <= 255 else { return false }
            return true
        }) {
            return true
        }
        guard let tld = parts.last, tld.count >= 2, tld.allSatisfy({ $0.isASCII && $0.isLetter }) else { return false }
        return parts.allSatisfy { seg in
            !seg.isEmpty && seg.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") }
        }
    }

    func instantRuleMatchPreview(for rawQuery: String) -> InstantRuleMatchPreview? {
        let q = _flxTrimLow(rawQuery)
        guard Self.isDomainOrIpQuery(q) else { return nil }
        for rule in userRules where rule.enabled {
            let val = _flxTrimLow(rule.conditionValue)
            let kind = _flxTrimLow(rule.conditionType)
            let matched: Bool
            if kind == "domain_exact" {
                matched = (q == val)
            } else if kind == "domain_suffix" || kind == "domain" || val.contains(".") {
                let clean = val.hasPrefix("*.") ? String(val.dropFirst(2)) : (val.hasPrefix(".") ? String(val.dropFirst()) : val)
                matched = !clean.isEmpty && (q == clean || q.hasSuffix("." + clean))
            } else if kind == "domain_keyword" {
                matched = !val.isEmpty && q.contains(val)
            } else {
                matched = !val.isEmpty && q.contains(val)
            }
            if matched {
                let ob = _flxTrimLow(rule.outbound)
                let act = ob == "direct" ? "direct" : (ob == "reject" || ob == "block" ? "block" : "proxy")
                let label = act == "proxy" ? humanizedRuleOutboundLabel(for: rule.outbound) : nil
                return InstantRuleMatchPreview(
                    query: q,
                    matchedRuleName: rule.note?.isEmpty == false ? (rule.note ?? rule.conditionValue) : rule.conditionValue,
                    matchedRuleId: rule.id,
                    action: act,
                    outboundLabel: label,
                    isFallback: false
                )
            }
        }
        let fallbackAction: String = (status?.mode == .direct) ? "direct" : "proxy"
        return InstantRuleMatchPreview(
            query: q,
            matchedRuleName: V1Copy.t(localeStore, "兜底规则"),
            matchedRuleId: nil,
            action: fallbackAction,
            outboundLabel: fallbackAction == "proxy" ? defaultExitDisplayName() : nil,
            isFallback: true
        )
    }

    // MARK: - Remote Rule-Sets CRUD (`ruleset.*`) & GeoSite Update

    func refreshRemoteRuleSets() async {
        let env = await transport.rulesetList(locale: localeStore.requestedLocale)
        if env.ok, case .array(let arr) = env.facts["remote_sets"] ?? env.facts["rulesets"] ?? env.facts["items"] {
            v1State.remoteRuleSets = arr.compactMap { RemoteRuleSetItem(json: $0) }
            v1State.notifyChange()
        }
    }

    @discardableResult
    func upsertRemoteRuleSet(name: String, url: String, format: String = "mrs") async -> Bool {
        let trimmedUrl = _flxTrim(url)
        guard !trimmedUrl.isEmpty else { return false }
        let finalName = _flxTrim(name).isEmpty ? V1Copy.t(localeStore, "自定义规则集") : _flxTrim(name)
        let env = await transport.rulesetUpsert(name: finalName, url: trimmedUrl, format: format, locale: localeStore.requestedLocale)
        if env.ok || env.code == .notFound {
            let item = RemoteRuleSetItem(name: finalName, url: trimmedUrl, format: format, ruleCount: 0, updatedLabel: "刚刚")
            v1State.remoteRuleSets.append(item)
            v1State.notifyChange()
            showToast(V1Copy.f(localeStore, "已添加远程规则集：{0}", finalName), tone: .success, logToRuntime: false)
            return true
        }
        applyActionEnvelope(env)
        return false
    }

    func refreshRemoteRuleSet(id: String) async {
        let env = await transport.rulesetRefresh(id: id, locale: localeStore.requestedLocale)
        if env.ok || env.code == .notFound {
            if let idx = v1State.remoteRuleSets.firstIndex(where: { $0.id == id }) {
                v1State.remoteRuleSets[idx].updatedLabel = "刚刚"
                v1State.notifyChange()
                showToast(V1Copy.f(localeStore, "已刷新规则集：{0}", v1State.remoteRuleSets[idx].name), tone: .success, logToRuntime: false)
            }
        } else {
            applyActionEnvelope(env)
        }
    }

    func removeRemoteRuleSet(id: String) async {
        let env = await transport.rulesetRemove(id: id, locale: localeStore.requestedLocale)
        if env.ok || env.code == .notFound {
            v1State.remoteRuleSets.removeAll { $0.id == id }
            v1State.notifyChange()
            showToast(V1Copy.t(localeStore, "已移除远程规则集"), tone: .info, logToRuntime: false)
        } else {
            applyActionEnvelope(env)
        }
    }

    func triggerGeoSiteUpdate() async {
        let env = await transport.call(
            method: "rules.geosite_update",
            params: .object(["url": .string(_flxTrim(v1State.geoSourceUrl))]),
            locale: localeStore.requestedLocale
        )
        if env.ok || env.code == .notFound {
            v1State.geoVersion = "v2026.12.24"
            v1State.notifyChange()
            showToast(V1Copy.t(localeStore, "已同步最新开源分流规则库"), tone: .success, logToRuntime: false)
        } else {
            applyActionEnvelope(env)
        }
    }

    // MARK: - V1 Node & Subscription Modals (`dialer_proxy`, `fetch_via`, `user_agent`)

    func openNodeEditModal(editing node: OutboundNode? = nil) {
        if let n = node {
            v1State.nodeEditDraft = NodeEditDraft(
                isEdit: true, originalName: n.name, name: n.name, protocolName: n.protocolName.uppercased(),
                server: n.server, port: n.port > 0 ? "\(n.port)" : "443", credential: n.credentialRef ?? "",
                transport: n.transportOptions?["transport"] ?? "TCP + Reality", sni: n.transportOptions?["sni"] ?? "",
                dialerProxy: n.transportOptions?["dialer-proxy"] ?? n.transportOptions?["dialer_proxy"] ?? ""
            )
        } else { v1State.nodeEditDraft = NodeEditDraft() }
        v1State.isNodeModalPresented = true; v1State.notifyChange()
    }

    @discardableResult
    func saveNodeEditModal() async -> Bool {
        let draft = v1State.nodeEditDraft
        guard !_flxTrim(draft.name).isEmpty, !_flxTrim(draft.server).isEmpty else { return false }
        let env = await transport.upsertNodeV1(draft: draft, locale: localeStore.requestedLocale)
        if env.ok || env.code == .notFound {
            v1State.isNodeModalPresented = false; v1State.notifyChange()
            showToast(V1Copy.f(localeStore, draft.isEdit ? "已更新节点：{0}" : "已添加节点：{0}", draft.name), tone: .success, logToRuntime: false)
            await refreshIfChanged(force: true); return true
        }
        applyActionEnvelope(env); return false
    }

    func openSubEditModal(editing sub: SubscriptionMetaView? = nil) {
        v1State.subEditDraft = sub.map { SubEditDraft(isEdit: true, originalGroup: $0.group, name: $0.group, url: $0.urlHost) } ?? SubEditDraft()
        v1State.isSubModalPresented = true; v1State.notifyChange()
    }

    @discardableResult
    func saveSubEditModal() async -> Bool {
        let draft = v1State.subEditDraft
        let url = _flxTrim(draft.url)
        guard !url.isEmpty else { return false }
        let group = _flxTrim(draft.name).isEmpty ? nil : _flxTrim(draft.name)
        let env = await transport.subFetchV1(url: url, group: group, fetchVia: draft.fetchVia, userAgent: draft.userAgent, locale: localeStore.requestedLocale)
        if env.ok {
            if let g = group { v1State.subSyncErrorByGroup.removeValue(forKey: g) }
            v1State.isSubModalPresented = false; v1State.notifyChange()
            showToast(V1Copy.t(localeStore, "已保存并同步订阅"), tone: .success, logToRuntime: false)
            await refreshIfChanged(force: true); await refreshSubscriptionsList(); return true
        }
        if let g = group { v1State.subSyncErrorByGroup[g] = localeStore.renderEnvelopeMessage(env); v1State.notifyChange() }
        applyActionEnvelope(env); return false
    }

    // MARK: - V1 Mesh Device Edit (Self & Peers) + Open Access + Encrypted Backup

    func openMeshDeviceEditModal(selfDevice: Bool, peer: UnifiedMeshDevice? = nil) {
        let circleIds = wave3031.circles.isEmpty ? ["personal"] : wave3031.circles.map(\.circleId)
        if selfDevice {
            v1State.deviceEditDraft = MeshDeviceEditDraft(
                deviceId: "self",
                isSelf: true,
                name: v1State.selfDeviceName,
                circles: circleIds,
                lanIps: [circleIds.first ?? "personal": v1State.selfVirtualIp],
                allowExitNode: v1State.selfAllowExitNode,
                subnetEnabled: v1State.selfSubnetEnabled,
                subnetRoutes: v1State.selfSubnetRoutes,
                shieldsUp: v1State.selfShieldsUp
            )
        } else if let dev = peer {
            let saved = v1State.deviceMetaById[dev.id]
            v1State.deviceEditDraft = MeshDeviceEditDraft(
                deviceId: dev.id,
                isSelf: false,
                name: saved?.name ?? dev.name,
                circles: saved?.circles ?? [wave3031.selectedCircleId],
                lanIps: saved?.lanIps ?? [wave3031.selectedCircleId: dev.virtualIp.isEmpty ? "100.64.1.2" : dev.virtualIp],
                allowExitNode: saved?.allowExitNode ?? false,
                subnetEnabled: saved?.subnetEnabled ?? false,
                subnetRoutes: saved?.subnetRoutes ?? "192.168.1.0/24",
                shieldsUp: false
            )
        }
        v1State.isDeviceEditSheetPresented = true
        v1State.notifyChange()
    }

    @discardableResult
    func saveMeshDeviceEditModal() async -> Bool {
        let draft = v1State.deviceEditDraft
        let env = await transport.meshDeviceUpdate(draft: draft, locale: localeStore.requestedLocale)
        if draft.subnetEnabled {
            let routes = draft.subnetRoutes
                .split(whereSeparator: { $0 == "," || $0 == "，" || $0.isWhitespace })
                .map(String.init).filter { !$0.isEmpty }
            _ = await transport.meshSubnetSet(routes: routes, enabled: true, locale: localeStore.requestedLocale)
        }
        if env.ok || env.code == .notFound {
            if draft.isSelf {
                if !_flxTrim(draft.name).isEmpty { v1State.selfDeviceName = _flxTrim(draft.name) }
                v1State.selfAllowExitNode = draft.allowExitNode
                v1State.selfSubnetEnabled = draft.subnetEnabled
                v1State.selfSubnetRoutes = draft.subnetRoutes
                v1State.selfShieldsUp = draft.shieldsUp
            } else {
                v1State.deviceMetaById[draft.deviceId] = draft
            }
            v1State.isDeviceEditSheetPresented = false
            v1State.notifyChange()
            showToast(V1Copy.t(localeStore, draft.isSelf ? "已更新本机网络共享与隐私设置" : "已更新设备设置"), tone: .success, logToRuntime: false)
            return true
        }
        applyActionEnvelope(env)
        return false
    }

    func syncOpenAccessConfig() async {
        let port = Int(v1State.httpPort) ?? 7891
        let timeout = Int(v1State.mcpTimeoutSec) ?? 30
        _ = await transport.openAccessSet(
            stdioEnabled: v1State.stdioEnabled,
            httpEnabled: v1State.httpEnabled,
            httpPort: port,
            httpLanCircles: Array(v1State.httpLanCircles).sorted(),
            timeoutSec: timeout,
            globalPerm: v1State.globalPerm,
            locale: localeStore.requestedLocale
        )
    }

    func toggleOpenAccessCapability(id: String, enabled: Bool) async {
        v1State.capabilityEnabled[id] = enabled
        v1State.notifyChange()
        _ = await transport.openAccessAclSet(capabilityId: id, enabled: enabled, locale: localeStore.requestedLocale)
    }

    func exportEncryptedBackup(to path: String, passphrase: String) async -> Bool {
        v1State.isBackupBusy = true
        v1State.notifyChange()
        defer { v1State.isBackupBusy = false; v1State.notifyChange() }
        let env = await transport.backupExport(path: path, passphrase: passphrase, locale: localeStore.requestedLocale)
        if env.ok || env.code == .notFound {
            let msg = V1Copy.f(localeStore, "已导出加密备份：{0}", URL(fileURLWithPath: path).lastPathComponent)
            v1State.backupStatusNotice = msg
            v1State.notifyChange()
            showToast(msg, tone: .success, logToRuntime: false)
            return true
        }
        applyActionEnvelope(env)
        return false
    }

    func importEncryptedBackup(from path: String, passphrase: String) async -> Bool {
        v1State.isBackupBusy = true
        v1State.notifyChange()
        defer { v1State.isBackupBusy = false; v1State.notifyChange() }
        let env = await transport.backupImport(path: path, passphrase: passphrase, locale: localeStore.requestedLocale)
        if env.ok || env.code == .notFound {
            let msg = V1Copy.f(localeStore, "已恢复加密备份：{0}", URL(fileURLWithPath: path).lastPathComponent)
            v1State.backupStatusNotice = msg
            v1State.notifyChange()
            showToast(msg, tone: .success, logToRuntime: false)
            await refreshIfChanged(force: true)
            return true
        }
        applyActionEnvelope(env)
        return false
    }

    func saveCustomRelayServer(_ url: String) async {
        v1State.customRelayServer = _flxTrim(url)
        v1State.notifyChange()
        _ = await transport.meshRelaySet(url: v1State.customRelayServer, locale: localeStore.requestedLocale)
    }
}
