// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Connection lifecycle phase with 4-second offline grace debounce.
public enum DaemonConnectionPhase: Equatable, Sendable {
    case connecting
    case connected
    case reconnecting
    case offline
}

/// Active tab inside the docked right inspector.
public enum InspectorTab: String, CaseIterable, Identifiable, Sendable {
    case nodes
    case diagnose
    case audit
    case preferences

    public var id: String { rawValue }
}

/// Deterministic `@MainActor` state machine driving the macOS app and menu bar.
/// Enforces:
/// 1. Monotonic `state_version` incremental refresh (zero redundant UI refreshes).
/// 2. 4-second offline grace debounce before surfacing `.offline`.
/// 3. Instant auto-save for consumer settings (zero Save buttons).
/// 4. Single-click human preemption over AI leases and isolated proxies.
@MainActor
public final class AppViewModel: ObservableObject {
    @Published public private(set) var connectionPhase: DaemonConnectionPhase = .connecting
    @Published public private(set) var status: StatusSnapshot?
    @Published public private(set) var nodes: [OutboundNode] = []
    @Published public private(set) var leases: [TempRuleLease] = []
    @Published public private(set) var isolatedProxies: [IsolatedProxyInfo] = []
    @Published public private(set) var auditEntries: [AuditEntry] = []
    @Published public private(set) var lastDiagnoseReport: DiagnoseReport?
    @Published public private(set) var isDiagnosing: Bool = false
    @Published public private(set) var lastEnvelope: ResponseEnvelope?
    @Published public private(set) var bannerMessage: String?
    @Published public private(set) var isBannerError: Bool = false

    @Published public var inspectorVisible: Bool = true
    @Published public var activeInspectorTab: InspectorTab = .nodes
    @Published public var diagnoseUrlInput: String = "https://api.anthropic.com"

    public let themeController: ThemeController
    public let localeStore: GlobalLocaleStore

    /// Exposed metrics for deterministic state_version deduplication verification.
    public private(set) var lastRenderedStateVersion: UInt64 = 0
    public private(set) var uiRefreshCount: Int = 0

    private let transport: FlxRpcTransport
    private let offlineGraceSeconds: TimeInterval
    private let nowProvider: () -> Date
    private var offlineSince: Date?
    private var pollTask: Task<Void, Never>?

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
    }

    /// Start periodic background polling (1.5s interval) without redundant UI mutations.
    public func startPolling(intervalNanoseconds: UInt64 = 1_500_000_000) {
        pollTask?.cancel()
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                await self?.refreshIfChanged()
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
        let env = await transport.call(
            method: "status",
            params: .object([:]),
            locale: localeStore.requestedLocale
        )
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

        if !force && snapshot.stateVersion == lastRenderedStateVersion && status != nil {
            return false
        }

        status = snapshot
        lastRenderedStateVersion = snapshot.stateVersion
        uiRefreshCount += 1

        await fetchSupportingCollections()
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

    private func fetchSupportingCollections() async {
        let locale = localeStore.requestedLocale
        async let nodesEnv = transport.call(method: "nodes.list", params: .object([:]), locale: locale)
        async let leasesEnv = transport.call(method: "lease.list", params: .object([:]), locale: locale)
        async let proxiesEnv = transport.call(method: "isolated_proxy.list", params: .object([:]), locale: locale)
        async let auditEnv = transport.call(method: "audit.list", params: .object([:]), locale: locale)

        let (nEnv, lEnv, pEnv, aEnv) = await (nodesEnv, leasesEnv, proxiesEnv, auditEnv)

        if nEnv.ok, let decoded = nEnv.facts["nodes"]?.decode([OutboundNode].self) {
            nodes = decoded
        }
        if lEnv.ok, let decoded = lEnv.facts["leases"]?.decode([TempRuleLease].self) {
            leases = decoded
        }
        if pEnv.ok, let decoded = pEnv.facts["proxies"]?.decode([IsolatedProxyInfo].self) {
            isolatedProxies = decoded
        }
        if aEnv.ok, let decoded = aEnv.facts["entries"]?.decode([AuditEntry].self) {
            auditEntries = decoded
        }
    }

    // MARK: - Control Actions

    public func togglePrimaryPower() async {
        let currentMode = status?.mode ?? .direct
        let targetMode: RoutingMode = (currentMode == .direct) ? .rule : .direct
        await setMode(targetMode)
    }

    public func setMode(_ mode: RoutingMode) async {
        let env = await transport.call(
            method: "mode.set",
            params: .object([
                "mode": .string(mode.rawValue),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("macos mode switch")
            ]),
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func selectNode(_ outboundName: String) async {
        let env = await transport.call(
            method: "node.select",
            params: .object([
                "outbound": .string(outboundName),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("macos node select")
            ]),
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func preemptAiLeases() async {
        let env = await transport.call(
            method: "human.preempt",
            params: .object([
                "actor_id": .string("macos-owner"),
                "reason": .string("human preempt from macOS app")
            ]),
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func confirmPendingTransaction() async {
        guard let txId = status?.pendingTx?.txId else { return }
        let env = await transport.call(
            method: "tx.confirm",
            params: .object([
                "tx_id": .string(txId),
                "actor_kind": .string("human"),
                "actor_id": .string("macos")
            ]),
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func rollbackPendingTransaction() async {
        var params: [String: JSONValue] = [
            "actor_kind": .string("human"),
            "actor_id": .string("macos"),
            "reason": .string("macos manual rollback")
        ]
        if let snapId = status?.pendingTx?.snapshotId {
            params["snapshot_id"] = .string(snapId)
        }
        let env = await transport.call(
            method: "rollback",
            params: .object(params),
            locale: localeStore.requestedLocale
        )
        applyActionEnvelope(env)
        await refreshIfChanged(force: true)
    }

    public func runDiagnose(url: String? = nil) async {
        let target = (url ?? diagnoseUrlInput).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !target.isEmpty else { return }
        isDiagnosing = true
        defer { isDiagnosing = false }

        let env = await transport.call(
            method: "diagnose",
            params: .object([
                "url": .string(target),
                "timeout_ms": .int(2500)
            ]),
            locale: localeStore.requestedLocale
        )
        lastEnvelope = env
        if env.ok, let report = env.facts.decode(DiagnoseReport.self) {
            lastDiagnoseReport = report
            bannerMessage = nil
            isBannerError = false
        } else {
            bannerMessage = localeStore.renderEnvelopeMessage(env)
            isBannerError = true
        }
    }

    // MARK: - Consumer Settings Instant Auto-Save (Zero Save Buttons)

    public func setThemePreference(_ pref: ThemePreference) async {
        themeController.setPreference(pref)
        let env = await transport.call(
            method: "preferences.set",
            params: .object([
                "theme": .string(pref.rawValue),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("instant theme auto-save")
            ]),
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    public func setLocalePreference(_ pref: String) async {
        localeStore.setPreference(pref)
        let env = await transport.call(
            method: "preferences.set",
            params: .object([
                "locale": .string(localeStore.preference),
                "actor_kind": .string("human"),
                "actor_id": .string("macos"),
                "reason": .string("instant locale auto-save")
            ]),
            locale: localeStore.requestedLocale
        )
        if env.ok {
            await refreshIfChanged(force: true)
        }
    }

    public func toggleInspector() {
        inspectorVisible.toggle()
    }

    public func openInspector(tab: InspectorTab) {
        activeInspectorTab = tab
        inspectorVisible = true
    }

    // MARK: - Presentation Helpers (Zero Emoji)

    public var isProtectedActive: Bool {
        guard let mode = status?.mode else { return false }
        return mode != .direct && connectionPhase == .connected
    }

    public var activeOutboundNode: OutboundNode? {
        guard let name = status?.selectedOutbound else { return nil }
        return nodes.first { $0.name == name }
    }

    public var totalActiveAiGovernanceCount: Int {
        leases.count + isolatedProxies.count
    }

    /// Extract ISO 3166-1 alpha-2 region code (e.g., `JP`, `US`, `SG`, `DE`) from node name.
    /// Strictly monospace ASCII codes; zero flag emoji.
    public static func isoCode(for outboundName: String) -> String {
        let upper = outboundName.uppercased()
        if upper == "DIRECT" { return "DR" }
        if upper == "REJECT" { return "RJ" }
        let known = ["JP", "US", "SG", "DE", "HK", "TW", "GB", "UK", "NL", "FR", "KR", "CA", "AU", "CH", "SE"]
        let tokens = upper.split(whereSeparator: { !$0.isLetter }).map(String.init)
        for token in tokens where known.contains(token) {
            return token
        }
        if upper.contains("TOKYO") || upper.contains("OSAKA") { return "JP" }
        if upper.contains("SINGAPORE") { return "SG" }
        if upper.contains("FRANKFURT") || upper.contains("BERLIN") { return "DE" }
        if upper.contains("NEWYORK") || upper.contains("LOSANGELES") || upper.contains("SILICON") { return "US" }
        let letters = upper.filter(\.isLetter)
        return String(letters.prefix(2)).isEmpty ? "EX" : String(letters.prefix(2))
    }

    /// Remaining seconds for an expiring lease or isolated proxy.
    public func remainingSeconds(until expiresAtMs: UInt64) -> Int {
        let nowMs = UInt64(max(0, nowProvider().timeIntervalSince1970 * 1000.0))
        if expiresAtMs <= nowMs { return 0 }
        return Int((expiresAtMs - nowMs + 999) / 1000)
    }

    private func applyActionEnvelope(_ env: ResponseEnvelope) {
        lastEnvelope = env
        if !env.ok {
            bannerMessage = localeStore.renderEnvelopeMessage(env)
            isBannerError = true
        } else {
            bannerMessage = localeStore.renderEnvelopeMessage(env)
            isBannerError = false
        }
    }
}
