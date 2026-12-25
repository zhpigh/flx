// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Connection lifecycle phase with 4-second offline grace debounce.
public enum DaemonConnectionPhase: Equatable, Sendable {
    case connecting
    case connected
    case reconnecting
    case offline
}

/// Seven top-level pages: 6 core rail pillars (`Home / Nodes / Rules / Mesh / AI / Logs`) + bottom `Settings`.
public enum AppPage: String, CaseIterable, Identifiable, Sendable {
    case home
    case connect
    case rules
    case devices
    case ai
    case logs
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
    @Published public var activePage: AppPage = .home
    private var _b: UInt64 = 1 << 26
    @inline(__always) private func _g(_ i: UInt64) -> Bool { (_b & (1 << i)) != 0 }
    @inline(never) private func _s(_ i: UInt64, _ v: Bool) { _notify(); if v { _b |= (1 << i) } else { _b &= ~(1 << i) } }
    @inline(__always) private func _si(_ i: UInt64, _ v: Bool) { if v { _b |= (1 << i) } else { _b &= ~(1 << i) } }

    public var advancedExpanded: Bool { get { _g(0) } set { _s(0, newValue) } }
    public var status: StatusSnapshot? { willSet { _notify() } }
    public var isSysProxyEnabled: Bool { get { _g(1) } set { _s(1, newValue) } }
    public var isTogglingSysProxy: Bool { get { _g(2) } set { _s(2, newValue) } }
    public var trafficStats: TrafficStats = .zero { willSet { _notify() } }
    public var trafficHistory: [Double] = [] { willSet { _notify() } }
    public var recentConnections: [TrafficConnectionRecord] = [] { willSet { _notify() } }

    public var nodes: [OutboundNode] = [] { willSet { _notify() } didSet { v1State.nodeCache.invalidate() } }
    public var nodeSearchQuery: String = "" { willSet { _notify() } }
    public var isTestingLatency: Bool { get { _g(3) } set { _s(3, newValue) } }
    public var latencyByNode: [String: UInt64] = [:] { willSet { _notify() } }
    public var latencyFailedNodes: Set<String> = [] { willSet { _notify() } }

    public var leases: [TempRuleLease] = [] { willSet { _notify() } }
    public var isolatedProxies: [IsolatedProxyInfo] = [] { willSet { _notify() } }
    public var auditEntries: [AuditEntry] = [] { willSet { _notify() } }

    public var lastHealReport: HealReport? { willSet { _notify() } }
    public var isHealing: Bool { get { _g(4) } set { _s(4, newValue) } }
    public var healTargetInput: String = "1.1.1.1:443" { willSet { _notify() } }

    public var isRecoveringNetwork: Bool { get { _g(5) } set { _s(5, newValue) } }
    public var lastNetworkRecoverResult: NetworkRecoverResult? { willSet { _notify() } }
    public var networkRecoverStatusMessage: String? { willSet { _notify() } }
    public var isNetworkRecoverError: Bool { get { _g(6) } set { _s(6, newValue) } }

    public var meshStatus: MeshStatusSnapshot? { willSet { _notify() } }
    public var meshPeers: [MeshPeerRecord] = [] { willSet { _notify() } }
    public var liquidStatus: LiquidStatusSnapshot? { willSet { _notify() } }
    public var liquidProbeTarget: String = "" { willSet { _notify() } }
    public var lastLiquidDecision: LiquidRouteDecision? { willSet { _notify() } }
    public var isResolvingLiquidRoute: Bool { get { _g(7) } set { _s(7, newValue) } }
    public var isUpdatingLiquidPolicy: Bool { get { _g(8) } set { _s(8, newValue) } }
    public var liquidError: String? { willSet { _notify() } }

    public var isPairSheetPresented: Bool { get { _g(9) } set { _s(9, newValue) } }
    public var pairSheetInitialJoinMode: Bool { get { _g(10) } set { _s(10, newValue) } }
    public var activePairSession: PairCreateResult? { willSet { _notify() } }
    public var isCreatingPair: Bool { get { _g(11) } set { _s(11, newValue) } }
    public var isJoiningPair: Bool { get { _g(12) } set { _s(12, newValue) } }
    public var lastPairInspectResult: PairInspectResult? { willSet { _notify() } }
    public var pairJoinError: String? { willSet { _notify() } }
    public var pairRelayInput: String = "" { willSet { _notify() } }
    public var pairError: String? { willSet { _notify() } }
    public var pairCopied: Bool { get { _g(13) } set { _s(13, newValue) } }

    public var sysProxyStatus: SysProxyStatusReport? { willSet { _notify() } }
    public var isAddSheetPresented: Bool { get { _g(14) } set { _s(14, newValue) } }
    public var addInputText: String = "" { willSet { _notify() } }
    public var isAddingNodes: Bool { get { _g(15) } set { _s(15, newValue) } }
    public var lastSubFetchResult: SubFetchResult? { willSet { _notify() } }
    public var lastImportResult: NodesImportResult? { willSet { _notify() } }
    public var lastAddError: String? { willSet { _notify() } }

    public var userRules: [UserRuleView] = [] { willSet { _notify() } }
    public var nodePolicies: [String: NodePolicyView] = [:] { willSet { _notify() } }
    public var servicePacks: [ServicePackSummary] = [] { willSet { _notify() } }
    public var regionGroups: [RegionGroupSummary] = [] { willSet { _notify() } }
    public var isLoadingRules: Bool { get { _g(16) } set { _s(16, newValue) } }
    public var isMutatingRule: Bool { get { _g(17) } set { _s(17, newValue) } }
    public var ruleFeedbackMessage: String? { willSet { _notify() } }
    public var isRuleFeedbackError: Bool { get { _g(18) } set { _s(18, newValue) } }
    public var lastRuleMutationError: String? { willSet { _notify() } }
    public var isTestingRule: Bool { get { _g(19) } set { _s(19, newValue) } }
    public var lastRuleTestResult: RulesTestResult? { willSet { _notify() } }
    public var lastRuleTestError: String? { willSet { _notify() } }
    public var isAddRuleSheetPresented: Bool { get { _g(20) } set { _s(20, newValue) } }
    public var pendingDroppedApp: DroppedAppDraft? { willSet { _notify() } }
    public var editingRule: UserRuleView? { willSet { _notify() } }
    public var geoPackStatus: GeoPackStatusSnapshot? { willSet { _notify() } }
    public var autoEvolveStatus: AutoEvolveStatusSnapshot? { willSet { _notify() } }
    public var isResettingAutoEvolve: Bool { get { _g(36) } set { _s(36, newValue) } }
    public var preferredConnectInspectorTab: String = "connections" { willSet { _notify() } }

    public var lastEnvelope: ResponseEnvelope? { willSet { _notify() } }
    public var activeToast: PageToast? { willSet { _notify() } }

    public var isRefreshingSubscriptions: Bool { get { _g(21) } set { _s(21, newValue) } }
    public var isMutatingSubscription: Bool { get { _g(22) } set { _s(22, newValue) } }
    public var isSubManagerSheetPresented: Bool { get { _g(23) } set { _s(23, newValue) } }
    public var subscriptions: [SubscriptionMetaView] = [] { willSet { _notify() } }
    public var subscriptionGroupOrder: [String] = [] { willSet { _notify() } }
    public var inspectedNodeName: String? { willSet { _notify() } }
    public var globalPreferredMode: RoutingMode = .rule { willSet { _notify() } }
    public var isModeOverriddenByNode: Bool { get { _g(24) } set { _s(24, newValue) } }
    public var nodeOverridePolicies: [String: NodeOverridePolicy] = [:] { willSet { _notify() } }
    public var runtimeLogEvents: [RuntimeLogEntry] = [] { willSet { _notify() } }
    public var logsClearedAtMs: UInt64 = 0 { willSet { _notify() } }
    public var hiddenAuditSeqWatermark: UInt64 = 0 { willSet { _notify() } }
    public var hiddenConnectionIdsOnClear: Set<String> = [] { willSet { _notify() } }
    public var launchAtLoginEnabled: Bool { get { _g(25) } set { _s(25, newValue) } }
    public var launchAtLoginStatusMessage: String? { willSet { _notify() } }
    public var autoRefreshSubscriptionsEnabled: Bool { get { _g(26) } set { _s(26, newValue) } }
    public var isClientAutoSelectActive: Bool { get { _g(27) } set { _s(27, newValue) } }

    public var trustedPeers: [TrustedPeerView] = [] { willSet { _notify() } }
    public var pendingPairRequests: [PendingPairRequest] = [] { willSet { _notify() } }
    public var isMutatingPeerLifecycle: Bool { get { _g(28) } set { _s(28, newValue) } }
    public var peerSubSummaries: [PeerSubSummaryItem] = [] { willSet { _notify() } }
    public var incomingSubShareRequests: [SubShareRequestView] = [] { willSet { _notify() } }
    public var activeSubShareGrants: [SubShareGrantView] = [] { willSet { _notify() } }
    public var isMutatingSubShare: Bool { get { _g(29) } set { _s(29, newValue) } }
    public var firewallDiagnosis: FirewallDiagnosis? { willSet { _notify() } }
    public var isRecheckingFirewall: Bool { get { _g(30) } set { _s(30, newValue) } }
    public var showFirewallClearedBanner: Bool { get { _g(31) } set { _s(31, newValue) } }
    public let wave3031: Wave3031State = Wave3031State()

    @inline(never) internal func _notify() { objectWillChange.send() }

    public let brainState: Wave48BrainState = Wave48BrainState()
    public let icebergState: Wave54ConfigState = Wave54ConfigState()
    public let liveConnState: Wave62LiveConnState = Wave62LiveConnState()
    public let v1State: V1ClientState = V1ClientState()
    public let themeController: ThemeController
    public let localeStore: GlobalLocaleStore
    public let permissionCenter: FlxPermissionCenter
    public let sovereignPrefsStore: SovereignPrefsStore?
    public let sovereignBrainStore: SovereignBrainStore?
    internal let nodeOverrideStore: NodeOverrideStore
    internal let autoRefreshStore: AutoRefreshPreferenceStore
    internal let launchAtLoginManager: LaunchAtLoginManaging

    public private(set) var lastRenderedStateVersion: UInt64 = 0
    public private(set) var uiRefreshCount: Int = 0

    internal let transport: FlxRpcTransport
    internal let offlineGraceSeconds: TimeInterval
    internal let toastAutoDismissSeconds: TimeInterval
    internal let nowProvider: () -> Date
    internal var offlineSince: Date?
    private struct _Priv {
        var pollTask: Task<Void, Never>?; var appNapActivityToken: NSObjectProtocol?; var lastProbeEpoch: UInt64 = 0
        var hydratedDevicesVersion: UInt64 = 0; var hydratedAdvancedVersion: UInt64 = 0
        var hydratedRulesVersion: UInt64 = 0; var hydratedLogsVersion: UInt64 = 0; var hydratedSubsVersion: UInt64 = 0
    }
    private var _p = _Priv()
    internal var toastDismissTask: Task<Void, Never>?; internal var firewallClearedTask: Task<Void, Never>?
    internal var networkWakeObserver: SystemNetworkWakeObserver?; internal var subAutoRefreshFailedAt: [String: Date] = [:]
    internal var isReconcilingModeOverride: Bool { get { _g(32) } set { _si(32, newValue) } }
    internal var didMigrateLegacyNodeOverrides: Bool { get { _g(33) } set { _si(33, newValue) } }
    internal var isAutoRefreshingSub: Bool { get { _g(34) } set { _si(34, newValue) } }
    internal var didInitialSubFetchForAutoRefresh: Bool { get { _g(35) } set { _si(35, newValue) } }
    internal var lastObservedDaemonLocale: String?; internal var lastObservedDaemonActiveLocale: String?
    internal var localLocaleMutationUntil: Date?

    public init(
        transport: FlxRpcTransport = UdsRpcClient(),
        themeController: ThemeController = ThemeController(),
        localeStore: GlobalLocaleStore? = nil,
        offlineGraceSeconds: TimeInterval = 4.0,
        toastAutoDismissSeconds: TimeInterval = 5.0,
        nowProvider: @escaping () -> Date = Date.init,
        nodeOverrideDefaults: UserDefaults = .standard,
        launchAtLoginManager: LaunchAtLoginManaging = NativeLaunchAtLoginManager(),
        deferLaunchAtLoginSync: Bool = true,
        permissionCenter: FlxPermissionCenter? = nil,
        sovereignPrefsStore: SovereignPrefsStore? = nil,
        sovereignBrainStore: SovereignBrainStore? = nil
    ) {
        self.transport = transport
        self.themeController = themeController
        self.localeStore = localeStore ?? GlobalLocaleStore()
        self.sovereignPrefsStore = sovereignPrefsStore
        self.sovereignBrainStore = sovereignBrainStore
        self.offlineGraceSeconds = offlineGraceSeconds
        self.toastAutoDismissSeconds = toastAutoDismissSeconds
        self.nowProvider = nowProvider
        let store = NodeOverrideStore(defaults: nodeOverrideDefaults)
        self.nodeOverrideStore = store
        let refreshStore = AutoRefreshPreferenceStore(defaults: nodeOverrideDefaults)
        self.autoRefreshStore = refreshStore
        self.launchAtLoginManager = launchAtLoginManager
        let pc = permissionCenter ?? FlxPermissionCenter(defaults: nodeOverrideDefaults)
        self.permissionCenter = pc
        self.nodeOverridePolicies = store.loadPolicies()
        self.subscriptionGroupOrder = store.loadSubscriptionGroupOrder()
        self.autoRefreshSubscriptionsEnabled = refreshStore.loadAutoRefreshEnabled()
        if !deferLaunchAtLoginSync { self.launchAtLoginEnabled = (launchAtLoginManager.currentState() == .enabled) }
        if let savedGlobalMode = store.loadGlobalPreferredMode() { self.globalPreferredMode = savedGlobalMode }
        if let b = sovereignBrainStore { self.brainState.config = b.current }
        self.wave3031.onChange = { [weak self] in self?.objectWillChange.send() }
        self.brainState.onChange = { [weak self] in self?.objectWillChange.send() }
        self.icebergState.onChange = { [weak self] in self?.objectWillChange.send() }
        self.liveConnState.onChange = { [weak self] in self?.objectWillChange.send() }
        self.v1State.onChange = { [weak self] in self?.objectWillChange.send() }
        pc.onStateChange = { [weak self] in self?.objectWillChange.send() }
    }
    deinit {
        _p.pollTask?.cancel(); toastDismissTask?.cancel(); firewallClearedTask?.cancel()
        networkWakeObserver?.stop(); sovereignPrefsStore?.stopWatching(); sovereignBrainStore?.stopWatching()
        if let token = _p.appNapActivityToken { ProcessInfo.processInfo.endActivity(token) }
    }

    /// Start periodic background polling (0.8s interval for <1s external locale/state hot sync) without redundant UI mutations.
    public func startPolling(intervalNanoseconds: UInt64 = 800_000_000) {
        _p.pollTask?.cancel()
        _p.pollTask = Task { [weak self] in
            while !Task.isCancelled {
                await self?.refreshIfChanged()
                if let self, self.connectionPhase == .connected {
                    if self.isSysProxyEnabled {
                        await self.fetchTrafficStats()
                        if self.activePage == .home || self.activePage == .connect || self.activePage == .logs {
                            await self.fetchConnections()
                        }
                    }
                    await self.tickAutoRefreshSubscriptionsIfDue()
                }
                try? await Task.sleep(nanoseconds: intervalNanoseconds)
            }
        }
    }

    public func stopPolling() { _p.pollTask?.cancel(); _p.pollTask = nil }

    /// Poll `status` and incrementally hydrate collections ONLY when `state_version` advances.
    /// Returns `true` if a state mutation triggered a UI refresh, `false` when skipped (0-flicker).
    @discardableResult
    public func refreshIfChanged(force: Bool = false) async -> Bool {
        let env = await transport.status(locale: localeStore.requestedLocale)
        lastEnvelope = env

        if env.code == .daemonUnreachable { handleDaemonUnreachable(env); return false }
        if !env.ok { offlineSince = nil; showToast(localeStore.renderEnvelopeMessage(env), tone: .error, logToRuntime: true); return false }
        offlineSince = nil
        if connectionPhase != .connected { connectionPhase = .connected }
        syncAppNapActivity()
        syncExternalDaemonLocaleIfNeeded(wireLocale: env.facts["locale"]?.stringValue, wireActiveLocale: env.facts["active_locale"]?.stringValue)

        if !force,
           status != nil,
           let wireVersion = env.facts["state_version"]?.uint64Value,
           wireVersion == lastRenderedStateVersion {
            if let enabled = env.facts["sysproxy_enabled"]?.boolValue, isSysProxyEnabled != enabled { isSysProxyEnabled = enabled }
            if let ep = env.facts["probe_epoch"]?.uint64Value, ep != _p.lastProbeEpoch {
                _p.lastProbeEpoch = ep; await refreshNodesLatencySnapshot()
            }
            return false
        }

        guard let snapshot = env.facts.decode(StatusSnapshot.self) else {
            return false
        }

        if let enabled = snapshot.sysproxyEnabled, isSysProxyEnabled != enabled {
            isSysProxyEnabled = enabled
        }
        syncAppNapActivity()

        if !force && snapshot.stateVersion == lastRenderedStateVersion && status != nil {
            return false
        }

        status = snapshot
        lastRenderedStateVersion = snapshot.stateVersion
        if let ep = env.facts["probe_epoch"]?.uint64Value { _p.lastProbeEpoch = ep }
        uiRefreshCount += 1

        await fetchPrimaryCollections(snapshot: snapshot)
        await reconcileOverrideFromSnapshot(snapshot)
        await hydrateSecondaryIfVisible(force: true)
        return true
    }

    /// Lazily hydrate Rules, Devices, Logs, AI, or collapsed Advanced settings ONLY when opened.
    public func hydrateSecondaryIfVisible(force: Bool = false) async {
        let version = lastRenderedStateVersion
        switch activePage {
        case .connect:
            if force || version == 0 || _p.hydratedRulesVersion != version {
                await refreshRules()
                if version > 0 { _p.hydratedRulesVersion = version }
            }
            if force || version == 0 || _p.hydratedSubsVersion != version {
                await fetchOutboundGroups()
                await refreshSubscriptionsList()
                if version > 0 { _p.hydratedSubsVersion = version }
            }
        case .rules:
            if force || version == 0 || _p.hydratedRulesVersion != version {
                await refreshRules()
                if version > 0 { _p.hydratedRulesVersion = version }
            }
        case .devices:
            if force || version == 0 || _p.hydratedDevicesVersion != version {
                await fetchDevicesCollections()
                if version > 0 { _p.hydratedDevicesVersion = version }
            }
        case .logs:
            if force || version == 0 || _p.hydratedLogsVersion != version {
                await refreshLogs()
                if version > 0 { _p.hydratedLogsVersion = version }
            }
        case .ai:
            if force || version == 0 || _p.hydratedAdvancedVersion != version {
                await fetchAdvancedCollections()
                if version > 0 { _p.hydratedAdvancedVersion = version }
            }
        case .settings where advancedExpanded:
            if force || version == 0 || _p.hydratedAdvancedVersion != version {
                await fetchAdvancedCollections()
                if version > 0 { _p.hydratedAdvancedVersion = version }
            }
        default:
            break
        }
    }

    public func selectPage(_ page: AppPage) {
        if liveConnState.isSheetPresented { closeLiveConnectionsSheet() }
        if activeToast?.page != page { dismissToast() }
        activePage = page
        if page == .connect || page == .rules || page == .devices || page == .ai || page == .logs
            || (page == .settings && advancedExpanded) {
            _flxRunTask { await self.hydrateSecondaryIfVisible() }
        }
    }

    public func setAdvancedExpanded(_ expanded: Bool) {
        advancedExpanded = expanded
        if expanded {
            _flxRunTask { await self.hydrateSecondaryIfVisible() }
        }
    }

    public var isProtectedActive: Bool { connectionPhase == .connected && isSysProxyEnabled }
    public var isAppNapActivityActive: Bool { _p.appNapActivityToken != nil }

    public func syncAppNapActivity() {
        if isProtectedActive {
            if _p.appNapActivityToken == nil {
                _p.appNapActivityToken = ProcessInfo.processInfo.beginActivity(options: .latencyCritical, reason: "flx active proxy forwarding")
            }
        } else if let token = _p.appNapActivityToken {
            ProcessInfo.processInfo.endActivity(token)
            _p.appNapActivityToken = nil
        }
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
            showToast(localeStore.renderEnvelopeMessage(env), tone: .error, logToRuntime: true)
        } else if activeToast?.tone == .error {
            dismissToast()
        }
    }
}
