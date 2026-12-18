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
    @Published public var liquidProbeTarget: String = ""
    @Published public var lastLiquidDecision: LiquidRouteDecision?
    @Published public var isResolvingLiquidRoute: Bool = false
    @Published public var isUpdatingLiquidPolicy: Bool = false
    @Published public var liquidError: String?

    @Published public var isPairSheetPresented: Bool = false
    @Published public var pairSheetInitialJoinMode: Bool = false
    @Published public var activePairSession: PairCreateResult?
    @Published public var isCreatingPair: Bool = false
    @Published public var isJoiningPair: Bool = false
    @Published public var lastPairInspectResult: PairInspectResult?
    @Published public var pairJoinError: String?
    @Published public var pairRelayInput: String = ""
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
    @Published public var nodePolicies: [String: NodePolicyView] = [:]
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
    @Published public var editingRule: UserRuleView?
    @Published public var preferredConnectInspectorTab: String = "connections"

    @Published public var lastEnvelope: ResponseEnvelope?
    @Published public var activeToast: PageToast?

    // Wave 14C / 15B / 16B: Subscriptions, per-node policies, logs, launch-at-login & auto-refresh
    @Published public var isRefreshingSubscriptions: Bool = false
    @Published public var isMutatingSubscription: Bool = false
    @Published public var isSubManagerSheetPresented: Bool = false
    @Published public var subscriptions: [SubscriptionMetaView] = []
    @Published public var subscriptionGroupOrder: [String] = []
    @Published public var inspectedNodeName: String?
    @Published public var globalPreferredMode: RoutingMode = .rule
    @Published public var isModeOverriddenByNode: Bool = false
    @Published public var nodeOverridePolicies: [String: NodeOverridePolicy] = [:]
    @Published public var runtimeLogEvents: [RuntimeLogEntry] = []
    @Published public var logsClearedAtMs: UInt64 = 0
    @Published public var hiddenAuditSeqWatermark: UInt64 = 0
    @Published public var hiddenConnectionIdsOnClear: Set<String> = []
    @Published public var launchAtLoginEnabled: Bool = false
    @Published public var launchAtLoginStatusMessage: String?
    @Published public var autoRefreshSubscriptionsEnabled: Bool = true
    @Published public var isClientAutoSelectActive: Bool = false

    // Wave 18A: Permanent pairing approvals, 3-state sovereign mesh, subscription sharing & firewall diagnose
    @Published public var trustedPeers: [TrustedPeerView] = []
    @Published public var pendingPairRequests: [PendingPairRequest] = []
    @Published public var isMutatingPeerLifecycle: Bool = false
    @Published public var peerSubSummaries: [PeerSubSummaryItem] = []
    @Published public var incomingSubShareRequests: [SubShareRequestView] = []
    @Published public var activeSubShareGrants: [SubShareGrantView] = []
    @Published public var isMutatingSubShare: Bool = false
    @Published public var firewallDiagnosis: FirewallDiagnosis?
    @Published public var isRecheckingFirewall: Bool = false
    @Published public var showFirewallClearedBanner: Bool = false
    @Published public var wave3031: Wave3031State = Wave3031State()

    public let brainState: Wave48BrainState = Wave48BrainState()
    public let icebergState: Wave54ConfigState = Wave54ConfigState()
    public let liveConnState: Wave62LiveConnState = Wave62LiveConnState()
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
    private var pollTask: Task<Void, Never>?
    internal var toastDismissTask: Task<Void, Never>?
    internal var firewallClearedTask: Task<Void, Never>?
    internal var networkWakeObserver: SystemNetworkWakeObserver?
    private var appNapActivityToken: NSObjectProtocol?
    private var hydratedDevicesVersion: UInt64 = 0
    private var hydratedAdvancedVersion: UInt64 = 0
    private var hydratedRulesVersion: UInt64 = 0
    private var hydratedLogsVersion: UInt64 = 0
    private var hydratedSubsVersion: UInt64 = 0
    internal var isReconcilingModeOverride: Bool = false; internal var didMigrateLegacyNodeOverrides: Bool = false
    internal var subAutoRefreshFailedAt: [String: Date] = [:]; internal var isAutoRefreshingSub: Bool = false
    internal var didInitialSubFetchForAutoRefresh: Bool = false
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
        self.brainState.onChange = { [weak self] in self?.objectWillChange.send() }
        self.icebergState.onChange = { [weak self] in self?.objectWillChange.send() }
        self.liveConnState.onChange = { [weak self] in self?.objectWillChange.send() }
        pc.onStateChange = { [weak self] in self?.objectWillChange.send() }
    }

    deinit {
        pollTask?.cancel(); toastDismissTask?.cancel(); firewallClearedTask?.cancel()
        networkWakeObserver?.stop(); sovereignPrefsStore?.stopWatching(); sovereignBrainStore?.stopWatching()
        if let token = appNapActivityToken { ProcessInfo.processInfo.endActivity(token) }
    }

    /// Start periodic background polling (0.8s interval for <1s external locale/state hot sync) without redundant UI mutations.
    public func startPolling(intervalNanoseconds: UInt64 = 800_000_000) {
        pollTask?.cancel()
        pollTask = Task { [weak self] in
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

    public func stopPolling() { pollTask?.cancel(); pollTask = nil }

    /// Poll `status` and incrementally hydrate collections ONLY when `state_version` advances.
    /// Returns `true` if a state mutation triggered a UI refresh, `false` when skipped (0-flicker).
    @discardableResult
    public func refreshIfChanged(force: Bool = false) async -> Bool {
        let env = await transport.status(locale: localeStore.requestedLocale)
        lastEnvelope = env

        if env.code == .daemonUnreachable { handleDaemonUnreachable(env); return false }
        if !env.ok {
            offlineSince = nil
            showToast(localeStore.renderEnvelopeMessage(env), tone: .error, logToRuntime: true)
            return false
        }
        offlineSince = nil
        if connectionPhase != .connected { connectionPhase = .connected }
        syncAppNapActivity()
        syncExternalDaemonLocaleIfNeeded(wireLocale: env.facts["locale"]?.stringValue, wireActiveLocale: env.facts["active_locale"]?.stringValue)

        if !force,
           status != nil,
           let wireVersion = env.facts["state_version"]?.uint64Value,
           wireVersion == lastRenderedStateVersion {
            if let enabled = env.facts["sysproxy_enabled"]?.boolValue, isSysProxyEnabled != enabled {
                isSysProxyEnabled = enabled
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
            if force || version == 0 || hydratedRulesVersion != version {
                await refreshRules()
                if version > 0 { hydratedRulesVersion = version }
            }
            if force || version == 0 || hydratedSubsVersion != version {
                await fetchOutboundGroups()
                await refreshSubscriptionsList()
                if version > 0 { hydratedSubsVersion = version }
            }
        case .rules:
            if force || version == 0 || hydratedRulesVersion != version {
                await refreshRules()
                if version > 0 { hydratedRulesVersion = version }
            }
        case .devices:
            if force || version == 0 || hydratedDevicesVersion != version {
                await fetchDevicesCollections()
                if version > 0 { hydratedDevicesVersion = version }
            }
        case .logs:
            if force || version == 0 || hydratedLogsVersion != version {
                await refreshLogs()
                if version > 0 { hydratedLogsVersion = version }
            }
        case .ai:
            if force || version == 0 || hydratedAdvancedVersion != version {
                await fetchAdvancedCollections()
                if version > 0 { hydratedAdvancedVersion = version }
            }
        case .settings where advancedExpanded:
            if force || version == 0 || hydratedAdvancedVersion != version {
                await fetchAdvancedCollections()
                if version > 0 { hydratedAdvancedVersion = version }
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
            Task { await hydrateSecondaryIfVisible() }
        }
    }

    public func setAdvancedExpanded(_ expanded: Bool) {
        advancedExpanded = expanded
        if expanded {
            Task { await hydrateSecondaryIfVisible() }
        }
    }

    public var isProtectedActive: Bool { connectionPhase == .connected && isSysProxyEnabled }
    public var isAppNapActivityActive: Bool { appNapActivityToken != nil }

    public func syncAppNapActivity() {
        if isProtectedActive {
            if appNapActivityToken == nil {
                appNapActivityToken = ProcessInfo.processInfo.beginActivity(options: .latencyCritical, reason: "flx active proxy forwarding")
            }
        } else if let token = appNapActivityToken {
            ProcessInfo.processInfo.endActivity(token)
            appNapActivityToken = nil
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
