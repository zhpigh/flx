// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Connection lifecycle phase with 4-second offline grace debounce.
public enum DaemonConnectionPhase: Equatable, Sendable {
    case connecting
    case connected
    case reconnecting
    case offline
}

/// Four core mission pages matching mgo/emo slim-rail architecture.
public enum AppPage: String, CaseIterable, Identifiable, Sendable {
    case connect
    case devices
    case ai
    case settings

    public var id: String { rawValue }
}

/// Deterministic `@MainActor` state machine driving the macOS app and menu bar.
/// Enforces:
/// 1. Monotonic `state_version` incremental refresh (zero redundant UI refreshes).
/// 2. 4-second offline grace debounce before surfacing `.offline`.
/// 3. Instant auto-save for consumer settings (zero Save buttons).
/// 4. Deferred hydration for Devices and collapsed Advanced settings on cold start.
@MainActor
public final class AppViewModel: ObservableObject {
    @Published public var connectionPhase: DaemonConnectionPhase = .connecting
    @Published public var activePage: AppPage = .connect
    @Published public var advancedExpanded: Bool = false

    @Published public var status: StatusSnapshot?
    @Published public var isSysProxyEnabled: Bool = false
    @Published public var isTogglingSysProxy: Bool = false
    @Published public var trafficStats: TrafficStats = .zero
    @Published public var trafficHistory: [Double] = []
    @Published public var recentConnections: [TrafficConnectionRecord] = []

    @Published public var nodes: [OutboundNode] = []
    @Published public var nodeSearchQuery: String = ""
    @Published public var isTestingLatency: Bool = false
    @Published public var latencyByNode: [String: UInt64] = [:]
    @Published public var latencyFailedNodes: Set<String> = []

    @Published public var leases: [TempRuleLease] = []
    @Published public var isolatedProxies: [IsolatedProxyInfo] = []
    @Published public var auditEntries: [AuditEntry] = []

    @Published public var lastHealReport: HealReport?
    @Published public var isHealing: Bool = false
    @Published public var healTargetInput: String = "1.1.1.1:443"

    @Published public var isRecoveringNetwork: Bool = false
    @Published public var lastNetworkRecoverResult: NetworkRecoverResult?
    @Published public var networkRecoverStatusMessage: String?
    @Published public var isNetworkRecoverError: Bool = false

    @Published public var meshStatus: MeshStatusSnapshot?
    @Published public var meshPeers: [MeshPeerRecord] = []
    @Published public var liquidStatus: LiquidStatusSnapshot?
    @Published public var liquidProbeTarget: String = "example.com:443"
    @Published public var lastLiquidDecision: LiquidRouteDecision?
    @Published public var isResolvingLiquidRoute: Bool = false
    @Published public var isUpdatingLiquidPolicy: Bool = false
    @Published public var liquidError: String?

    @Published public var isPairSheetPresented: Bool = false
    @Published public var activePairSession: PairCreateResult?
    @Published public var isCreatingPair: Bool = false
    @Published public var pairRelayInput: String = "https://relay.flx.example"
    @Published public var pairError: String?
    @Published public var pairCopied: Bool = false

    @Published public var sysProxyStatus: SysProxyStatusReport?
    @Published public var isAddSheetPresented: Bool = false
    @Published public var addInputText: String = ""
    @Published public var isAddingNodes: Bool = false
    @Published public var lastSubFetchResult: SubFetchResult?
    @Published public var lastImportResult: NodesImportResult?
    @Published public var lastAddError: String?

    @Published public var userRules: [UserRuleView] = []
    @Published public var servicePacks: [ServicePackSummary] = []
    @Published public var regionGroups: [RegionGroupSummary] = []
    @Published public var isLoadingRules: Bool = false
    @Published public var isMutatingRule: Bool = false
    @Published public var ruleFeedbackMessage: String?
    @Published public var isRuleFeedbackError: Bool = false
    @Published public var lastRuleMutationError: String?
    @Published public var isTestingRule: Bool = false
    @Published public var lastRuleTestResult: RulesTestResult?
    @Published public var lastRuleTestError: String?
    @Published public var isAddRuleSheetPresented: Bool = false
    @Published public var pendingDroppedApp: DroppedAppDraft?
    @Published public var preferredConnectInspectorTab: String = "connections"

    @Published public var lastEnvelope: ResponseEnvelope?
    @Published public var bannerMessage: String?
    @Published public var isBannerError: Bool = false

    public let themeController: ThemeController
    public let localeStore: GlobalLocaleStore

    /// Exposed metrics for deterministic state_version deduplication verification.
    public private(set) var lastRenderedStateVersion: UInt64 = 0
    public private(set) var uiRefreshCount: Int = 0

    internal let transport: FlxRpcTransport
    private let offlineGraceSeconds: TimeInterval
    internal let nowProvider: () -> Date
    private var offlineSince: Date?
    private var pollTask: Task<Void, Never>?
    internal var networkWakeObserver: SystemNetworkWakeObserver?
    private var hydratedDevicesVersion: UInt64 = 0
    private var hydratedAdvancedVersion: UInt64 = 0

    public init(
        transport: FlxRpcTransport = UdsRpcClient(),
        themeController: ThemeController = ThemeController(),
        localeStore: GlobalLocaleStore = GlobalLocaleStore(),
        offlineGraceSeconds: TimeInterval = 4.0,
        nowProvider: @escaping () -> Date = Date.init
    ) {
        self.transport = transport
        self.themeController = themeController
        self.localeStore = localeStore
        self.offlineGraceSeconds = offlineGraceSeconds
        self.nowProvider = nowProvider
    }

    deinit {
        pollTask?.cancel()
        networkWakeObserver?.stop()
    }

    /// Start periodic background polling (1.5s interval) without redundant UI mutations.
    public func startPolling(intervalNanoseconds: UInt64 = 1_500_000_000) {
        pollTask?.cancel()
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                await self?.refreshIfChanged()
                if let self, self.connectionPhase == .connected, self.isSysProxyEnabled {
                    await self.fetchTrafficStats()
                    if self.activePage == .connect {
                        await self.fetchConnections()
                    }
                }
                try? await Task.sleep(nanoseconds: intervalNanoseconds)
            }
        }
    }

    public func stopPolling() {
        pollTask?.cancel()
        pollTask = nil
    }

    /// Poll `status` and incrementally hydrate collections ONLY when `state_version` advances.
    /// Returns `true` if a state mutation triggered a UI refresh, `false` when skipped (0-flicker).
    @discardableResult
    public func refreshIfChanged(force: Bool = false) async -> Bool {
        let env = await transport.status(locale: localeStore.requestedLocale)
        lastEnvelope = env

        if env.code == .daemonUnreachable {
            handleDaemonUnreachable(env)
            return false
        }

        if !env.ok {
            offlineSince = nil
            bannerMessage = localeStore.renderEnvelopeMessage(env)
            isBannerError = true
            return false
        }

        offlineSince = nil
        if connectionPhase != .connected {
            connectionPhase = .connected
        }
        isBannerError = false

        guard let snapshot = env.facts.decode(StatusSnapshot.self) else {
            return false
        }

        if let enabled = snapshot.sysproxyEnabled, isSysProxyEnabled != enabled {
            isSysProxyEnabled = enabled
        }

        if !force && snapshot.stateVersion == lastRenderedStateVersion && status != nil {
            return false
        }

        status = snapshot
        lastRenderedStateVersion = snapshot.stateVersion
        uiRefreshCount += 1

        await fetchPrimaryCollections(snapshot: snapshot)
        await hydrateSecondaryIfVisible(force: true)
        return true
    }

    private func handleDaemonUnreachable(_ env: ResponseEnvelope) {
        let now = nowProvider()
        if let firstDrop = offlineSince {
            if now.timeIntervalSince(firstDrop) >= offlineGraceSeconds {
                if connectionPhase != .offline {
                    connectionPhase = .offline
                }
                bannerMessage = localeStore.renderEnvelopeMessage(env)
                isBannerError = true
            } else if connectionPhase != .reconnecting {
                connectionPhase = .reconnecting
            }
        } else {
            offlineSince = now
            if connectionPhase != .reconnecting {
                connectionPhase = .reconnecting
            }
        }
    }

    private func fetchPrimaryCollections(snapshot: StatusSnapshot) async {
        let locale = localeStore.requestedLocale
        let nEnv = await transport.listNodes(locale: locale)
        if nEnv.ok, let decoded = nEnv.facts["nodes"]?.decode([OutboundNode].self) {
            nodes = decoded
            for node in decoded {
                if let rtt = node.lastRttMs {
                    latencyByNode[node.name] = rtt
                    latencyFailedNodes.remove(node.name)
                }
            }
        }

        if snapshot.activeLeases > 0 {
            let lEnv = await transport.listLeases(locale: locale)
            if lEnv.ok, let decoded = lEnv.facts["leases"]?.decode([TempRuleLease].self) {
                leases = decoded
            }
        } else if !leases.isEmpty {
            leases = []
        }

        if snapshot.activeIsolatedProxies > 0 {
            let pEnv = await transport.listIsolatedProxies(locale: locale)
            if pEnv.ok, let decoded = pEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self) {
                isolatedProxies = decoded
            }
        } else if !isolatedProxies.isEmpty {
            isolatedProxies = []
        }
    }

    /// Lazily hydrate Devices or collapsed Advanced settings ONLY when opened.
    public func hydrateSecondaryIfVisible(force: Bool = false) async {
        let version = lastRenderedStateVersion
        if activePage == .devices {
            if force || version == 0 || hydratedDevicesVersion != version {
                await fetchDevicesCollections()
                if version > 0 { hydratedDevicesVersion = version }
            }
        } else if activePage == .ai || (activePage == .settings && advancedExpanded) {
            if force || version == 0 || hydratedAdvancedVersion != version {
                await fetchAdvancedCollections()
                if version > 0 { hydratedAdvancedVersion = version }
            }
        }
    }

    public func selectPage(_ page: AppPage) {
        activePage = page
        if page == .devices || page == .ai || (page == .settings && advancedExpanded) {
            Task { await hydrateSecondaryIfVisible() }
        }
    }

    public func setAdvancedExpanded(_ expanded: Bool) {
        advancedExpanded = expanded
        if expanded {
            Task { await hydrateSecondaryIfVisible() }
        }
    }

    // MARK: - Control Actions

    public func setMode(_ mode: RoutingMode) async {
        let env = await transport.setMode(mode, locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func selectNode(_ outboundName: String) async {
        let env = await transport.selectNode(outbound: outboundName, locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func preemptAiLeases() async {
        let env = await transport.humanPreempt(locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func confirmPendingTransaction() async {
        guard let txId = status?.pendingTx?.txId else { return }
        let env = await transport.confirmTransaction(txId: txId, locale: localeStore.requestedLocale)
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func rollbackPendingTransaction() async {
        let env = await transport.rollback(
            snapshotId: status?.pendingTx?.snapshotId,
            reason: "macos manual rollback",
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    // MARK: - Consumer Settings Instant Auto-Save (Zero Save Buttons)

    public func setThemePreference(_ pref: ThemePreference) async {
        themeController.setPreference(pref)
        let env = await transport.setPreferences(
            theme: pref,
            reason: "instant theme auto-save",
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    public func setLocalePreference(_ pref: String) async {
        localeStore.setPreference(pref)
        let env = await transport.setPreferences(
            localePref: localeStore.preference,
            reason: "instant locale auto-save",
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    // MARK: - Presentation Helpers (Zero Emoji)

    public var isProtectedActive: Bool {
        connectionPhase == .connected && isSysProxyEnabled
    }

    public var activeOutboundNode: OutboundNode? {
        guard let name = status?.selectedOutbound else { return nil }
        return nodes.first { $0.name == name }
    }

    public var totalActiveAiGovernanceCount: Int {
        max(status?.activeLeases ?? 0, leases.count) + max(status?.activeIsolatedProxies ?? 0, isolatedProxies.count)
    }

    internal func applyActionEnvelope(_ env: ResponseEnvelope) {
        lastEnvelope = env
        if !env.ok {
            bannerMessage = localeStore.renderEnvelopeMessage(env)
            isBannerError = true
        } else {
            bannerMessage = nil
            isBannerError = false
        }
    }
}
