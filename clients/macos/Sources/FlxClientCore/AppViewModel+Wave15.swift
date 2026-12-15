// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Wave 15B UX & Subscription Management extensions on `AppViewModel`:
/// - Page-scoped auto-dismissing Toast notifications (5s auto-dismiss, cleared on nav switch, logged to Logs)
/// - Full subscription lifecycle (`sub.list` / single `sub.refresh` / `sub.remove`)
/// - Manual node clearing (`sub.remove` `group: ""`) & timed-out node cleanup (`nodes.remove`)
@MainActor
public extension AppViewModel {
    // MARK: - Page-Scoped Toast Notifications

    /// Present a transient notification scoped to `page` (defaults to `activePage`),
    /// auto-dismissing after `toastAutoDismissSeconds` and recording errors/warnings in runtime logs.
    func showToast(
        _ message: String,
        tone: ToastTone = .info,
        page: AppPage? = nil,
        logToRuntime: Bool = true
    ) {
        let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            dismissToast()
            return
        }
        let targetPage = page ?? activePage
        let toast = PageToast(
            page: targetPage,
            message: trimmed,
            tone: tone,
            createdAt: nowProvider()
        )
        activeToast = toast

        if logToRuntime {
            let logCategory: RuntimeLogCategory = (tone == .error || tone == .warning) ? .warning : .connection
            appendRuntimeLog(category: logCategory, source: .system, summary: trimmed)
        }

        toastDismissTask?.cancel()
        let duration = toastAutoDismissSeconds
        guard duration > 0 else { return }
        let toastId = toast.id
        toastDismissTask = Task { [weak self] in
            let nanos = UInt64(duration * 1_000_000_000)
            try? await Task.sleep(nanoseconds: nanos)
            guard !Task.isCancelled else { return }
            if self?.activeToast?.id == toastId {
                self?.activeToast = nil
            }
        }
    }

    /// Immediately dismiss the active page toast and cancel any pending auto-dismiss timer.
    func dismissToast() {
        toastDismissTask?.cancel()
        toastDismissTask = nil
        activeToast = nil
    }

    /// Toast visible on the current page (strictly nil when scoped to another page).
    var visibleToastForCurrentPage: PageToast? {
        guard let toast = activeToast, toast.page == activePage else { return nil }
        return toast
    }

    /// Backward-compatible page-scoped view over `activeToast`.
    var bannerMessage: String? {
        get { visibleToastForCurrentPage?.message }
        set {
            if let value = newValue, !value.isEmpty {
                showToast(value, tone: isBannerError ? .error : .info, logToRuntime: false)
            } else {
                dismissToast()
            }
        }
    }

    /// Backward-compatible error tone flag over `activeToast`.
    var isBannerError: Bool {
        get { visibleToastForCurrentPage?.tone == .error }
        set {
            guard let current = activeToast else { return }
            let nextTone: ToastTone = newValue ? .error : (current.tone == .error ? .info : current.tone)
            if current.tone != nextTone {
                activeToast = PageToast(
                    id: current.id,
                    page: current.page,
                    message: current.message,
                    tone: nextTone,
                    createdAt: current.createdAt
                )
            }
        }
    }

    // MARK: - Subscription Listing, Single Refresh & Removal (`sub.list` / `sub.refresh` / `sub.remove`)

    /// Look up saved subscription metadata for a node group (nil for ungrouped/manual nodes).
    func subscription(forGroup rawGroup: String) -> SubscriptionMetaView? {
        guard !rawGroup.isEmpty else { return nil }
        return subscriptions.first { $0.group == rawGroup }
    }

    /// Ungrouped/manual non-builtin user nodes (`group == nil || group == ""`).
    var manualUserNodes: [OutboundNode] {
        userNodes.filter { ($0.group?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "").isEmpty }
    }

    /// User nodes that failed the latest latency probe (`latencyFailedNodes`).
    var timedOutUserNodes: [OutboundNode] {
        userNodes.filter { !$0.isInfoPlaceholder && latencyFailedNodes.contains($0.name) }
    }

    /// Fetch persisted subscription metadata via `sub.list` without mutating nodes.
    func refreshSubscriptionsList() async {
        let env = await transport.listSubscriptions(locale: localeStore.requestedLocale)
        if env.ok, let decoded = env.facts.decode(SubListResult.self) {
            subscriptions = decoded.subscriptions
            reconcileSubscriptionGroupOrder()
        }
    }

    /// Ensure all known subscription/named groups exist in `subscriptionGroupOrder` without altering
    /// any previously persisted ordering (prevents `sub.refresh` from causing group jumps).
    func reconcileSubscriptionGroupOrder(saveIfChanged: Bool = true) {
        var order = subscriptionGroupOrder
        var seen = Set(order)
        var changed = false

        for sub in subscriptions {
            let group = sub.group.trimmingCharacters(in: .whitespacesAndNewlines)
            if !group.isEmpty && !seen.contains(group) {
                order.append(group)
                seen.insert(group)
                changed = true
            }
        }
        for node in userNodes {
            let group = node.group?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if !group.isEmpty && !seen.contains(group) {
                order.append(group)
                seen.insert(group)
                changed = true
            }
        }

        if changed {
            subscriptionGroupOrder = order
            if saveIfChanged {
                nodeOverrideStore.saveSubscriptionGroupOrder(order)
            }
        }
    }

    /// Reorder a real subscription group via drag-and-drop and persist immediately to UserDefaults.
    @discardableResult
    func moveSubscriptionGroup(_ sourceGroup: String, to targetGroup: String) -> Bool {
        let source = sourceGroup.trimmingCharacters(in: .whitespacesAndNewlines)
        let target = targetGroup.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !source.isEmpty, !target.isEmpty, source != target else { return false }
        guard subscription(forGroup: source) != nil, subscription(forGroup: target) != nil else {
            return false
        }

        reconcileSubscriptionGroupOrder(saveIfChanged: false)
        var order = subscriptionGroupOrder
        if !order.contains(source) { order.append(source) }
        if !order.contains(target) { order.append(target) }
        guard let fromIndex = order.firstIndex(of: source),
              let toIndex = order.firstIndex(of: target),
              fromIndex != toIndex else {
            return false
        }
        order.remove(at: fromIndex)
        order.insert(source, at: toIndex)
        subscriptionGroupOrder = order
        nodeOverrideStore.saveSubscriptionGroupOrder(order)
        return true
    }

    /// Refresh a single real subscription group via `sub.refresh` while preserving custom rules.
    func refreshSingleSubscription(group: String) async {
        let trimmed = group.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !isRefreshingSubscriptions, !isMutatingSubscription else { return }
        isRefreshingSubscriptions = true
        defer { isRefreshingSubscriptions = false }

        let locale = localeStore.requestedLocale
        let env = await transport.refreshSubscription(group: trimmed, locale: locale)
        lastEnvelope = env
        if env.ok, let res = env.facts.decode(SubRefreshResult.self) {
            if let updatedMeta = res.subscription {
                if let idx = subscriptions.firstIndex(where: { $0.group == updatedMeta.group }) {
                    subscriptions[idx] = updatedMeta
                } else {
                    subscriptions.append(updatedMeta)
                }
            }
            showToast(
                localeStore.ui("subs.refreshed", params: ["subs": "1", "nodes": "\(res.importedCount)"]),
                tone: .success,
                logToRuntime: false
            )
            appendRuntimeLog(
                category: .connection,
                source: .system,
                summary: localeStore.ui(
                    "logs.ev_sub_refreshed",
                    params: ["group": trimmed, "count": "\(res.importedCount)"]
                )
            )
            await refreshIfChanged(force: true)
            await refreshSubscriptionsList()
        } else {
            let errText = localeStore.renderEnvelopeMessage(env)
            showToast(errText, tone: .error, logToRuntime: true)
        }
    }

    /// Remove a real subscription group (or clear manual ungrouped nodes when `group == ""`)
    /// via Wave 15B-Core `sub.remove`.
    @discardableResult
    func removeSubscription(group: String, removeNodes: Bool = true) async -> SubRemoveResult? {
        guard !isMutatingSubscription else { return nil }
        isMutatingSubscription = true
        defer { isMutatingSubscription = false }

        let trimmed = group.trimmingCharacters(in: .whitespacesAndNewlines)
        let affectedNames = Set(userNodes.filter {
            ($0.group?.trimmingCharacters(in: .whitespacesAndNewlines) ?? "") == trimmed
        }.map(\.name))
        let activeName = status?.selectedOutbound
        let activeWasRemoved = activeName.map { affectedNames.contains($0) } ?? false

        let env = await transport.removeSubscription(
            group: trimmed,
            removeNodes: removeNodes,
            reason: trimmed.isEmpty ? "clear manual nodes" : "remove subscription \(trimmed)",
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env

        guard env.ok, let res = env.facts.decode(SubRemoveResult.self) else {
            let errText = localeStore.renderEnvelopeMessage(env)
            showToast(errText, tone: .error, logToRuntime: true)
            return nil
        }

        if !trimmed.isEmpty {
            subscriptions.removeAll { $0.group == trimmed }
            if subscriptionGroupOrder.contains(trimmed) {
                subscriptionGroupOrder.removeAll { $0 == trimmed }
                nodeOverrideStore.saveSubscriptionGroupOrder(subscriptionGroupOrder)
            }
        }
        for name in affectedNames {
            latencyByNode.removeValue(forKey: name)
            latencyFailedNodes.remove(name)
            if nodeOverridePolicies.removeValue(forKey: name) != nil {
                nodeOverrideStore.savePolicies(nodeOverridePolicies)
            }
            if inspectedNodeName == name {
                inspectedNodeName = nil
            }
        }
        if activeWasRemoved && isModeOverriddenByNode {
            let prev = isReconcilingModeOverride
            isReconcilingModeOverride = true
            defer { isReconcilingModeOverride = prev }
            _ = await restoreGlobalPreferredMode(locale: localeStore.requestedLocale)
        }

        let feedback: String
        if trimmed.isEmpty {
            feedback = localeStore.ui("subs.manual_cleared", params: ["count": "\(res.removedNodesCount)"])
        } else {
            feedback = localeStore.ui(
                "subs.removed",
                params: ["group": trimmed, "count": "\(res.removedNodesCount)"]
            )
        }
        showToast(feedback, tone: .success, logToRuntime: false)
        appendRuntimeLog(
            category: .connection,
            source: .system,
            summary: trimmed.isEmpty
                ? localeStore.ui("logs.ev_manual_cleared", params: ["count": "\(res.removedNodesCount)"])
                : localeStore.ui(
                    "logs.ev_sub_removed",
                    params: ["group": trimmed, "count": "\(res.removedNodesCount)"]
                )
        )
        await refreshIfChanged(force: true)
        await refreshSubscriptionsList()
        return res
    }

    /// Delete all user nodes currently marked as timed out via `nodes.remove`.
    @discardableResult
    func cleanTimedOutNodes() async -> Int {
        guard !isMutatingSubscription else { return 0 }
        let targets = timedOutUserNodes
        guard !targets.isEmpty else {
            showToast(localeStore.ui("subs.no_timeout_nodes"), tone: .info, logToRuntime: false)
            return 0
        }

        isMutatingSubscription = true
        defer { isMutatingSubscription = false }

        var removedCount = 0
        for node in targets {
            let wasActive = (status?.selectedOutbound == node.name)
            let env = await transport.removeNode(name: node.name, locale: localeStore.requestedLocale)
            lastEnvelope = env
            if env.ok {
                removedCount += 1
                latencyByNode.removeValue(forKey: node.name)
                latencyFailedNodes.remove(node.name)
                let prev = isReconcilingModeOverride
                isReconcilingModeOverride = true
                defer { isReconcilingModeOverride = prev }
                await cleanupNodeOverride(for: node.name, wasActiveSelected: wasActive)
            }
        }

        showToast(
            localeStore.ui("subs.timeout_cleaned", params: ["count": "\(removedCount)"]),
            tone: .success,
            logToRuntime: true
        )
        await refreshIfChanged(force: true)
        await refreshSubscriptionsList()
        return removedCount
    }
}
