// SPDX-License-Identifier: Apache-2.0

import Foundation

@inline(never)
internal func _flxTrim(_ raw: String?) -> String {
    (raw ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
}

@inline(never)
private func _normKey(_ raw: String?) -> String { _flxTrim(raw).lowercased() }

public enum BrainEndpointKind: String, Equatable, Sendable {
    case localTool = "local_tool", cloudApi = "cloud_api", externalAgent = "external_agent"
}

public enum BrainReasoningEffort: String, Equatable, Sendable {
    case auto, off, low, medium, high
    public static let all: [BrainReasoningEffort] = [.auto, .off, .low, .medium, .high]

    @inline(never)
    public static func parse(_ raw: String?) -> BrainReasoningEffort {
        let s = _normKey(raw)
        if let e = BrainReasoningEffort(rawValue: s) { return e }
        if s == "none" || s == "disabled" { return .off }
        if s == "med" { return .medium }
        return s == "max" ? .high : .auto
    }
}

public enum BrainNetworkRoute: String, Equatable, Sendable {
    case followFlxSmart = "follow_flx_smart", direct = "direct", viaFlx = "via_flx"
    public static let all: [BrainNetworkRoute] = [.followFlxSmart, .direct, .viaFlx]
    public var rpcOverrideMode: String { self == .direct ? "direct" : (self == .viaFlx ? "flx" : "auto") }

    @inline(never)
    public static func parse(_ raw: String?) -> BrainNetworkRoute {
        let s = _normKey(raw)
        if s == "direct" { return .direct }
        return (s == "via_flx" || s == "via-flx" || s == "flx" || s == "proxy") ? .viaFlx : .followFlxSmart
    }
}

public enum BrainExternalGuardrail: String, Equatable, Sendable {
    case readOnlyQa = "read_only_qa"
    case localConfirmRequired = "local_confirm_required"
    case authorizedAuto = "authorized_auto"
    public static let all: [BrainExternalGuardrail] = [.readOnlyQa, .localConfirmRequired, .authorizedAuto]

    @inline(never)
    public static func parse(_ raw: String?) -> BrainExternalGuardrail {
        BrainExternalGuardrail(rawValue: _normKey(raw)) ?? .readOnlyQa
    }
}

public struct BrainAccountSlot: Sendable, CustomDebugStringConvertible {
    public var slotId: String
    public var label: String
    public var state: String
    public var cooldownUntilMs: Int64?
    public var vaultKeyRef: String?

    public init(slotId: String, label: String, state: String = "active", cooldownUntilMs: Int64? = nil, vaultKeyRef: String? = nil) {
        self.slotId = slotId; self.label = label; self.state = state
        self.cooldownUntilMs = cooldownUntilMs; self.vaultKeyRef = vaultKeyRef
    }
    public var debugDescription: String { "BrainAccountSlot(\(slotId), \(state), [REDACTED])" }
}

public struct BrainModelEntry: Sendable {
    public var id: String
    public var displayName: String
    public var capabilities: [String]
    public var supportsReasoning: Bool
    public var deprecated: Bool
    public var suggestedReplacement: String?
    public var benchStatus: String?
    public var ttftMs: Double?
    public var tokPerSec: Double?

    public init(
        id: String, displayName: String, capabilities: [String] = [], supportsReasoning: Bool = false,
        deprecated: Bool = false, suggestedReplacement: String? = nil, benchStatus: String? = nil,
        ttftMs: Double? = nil, tokPerSec: Double? = nil
    ) {
        self.id = id; self.displayName = displayName; self.capabilities = capabilities
        self.supportsReasoning = supportsReasoning; self.deprecated = deprecated
        self.suggestedReplacement = suggestedReplacement; self.benchStatus = benchStatus
        self.ttftMs = ttftMs; self.tokPerSec = tokPerSec
    }
}

public struct BrainEndpointEntry: Sendable {
    public var id: String
    public var displayName: String
    public var kind: BrainEndpointKind
    public var provider: String
    public var brandIconId: String?
    public var enabled: Bool
    public var baseUrl: String?
    public var selectedModelId: String?
    public var models: [BrainModelEntry]
    public var capabilities: [String]
    public var accountSlots: [BrainAccountSlot]
    public var networkRoute: BrainNetworkRoute
    public var externalGuardrail: BrainExternalGuardrail
    public var installed: Bool
    public var loggedIn: Bool

    public init(
        id: String, displayName: String, kind: BrainEndpointKind, provider: String,
        brandIconId: String? = nil, enabled: Bool = true, baseUrl: String? = nil,
        selectedModelId: String? = nil, models: [BrainModelEntry] = [], capabilities: [String] = [],
        accountSlots: [BrainAccountSlot] = [], networkRoute: BrainNetworkRoute = .followFlxSmart,
        externalGuardrail: BrainExternalGuardrail = .readOnlyQa, installed: Bool = false, loggedIn: Bool = false
    ) {
        self.id = id; self.displayName = displayName; self.kind = kind; self.provider = provider
        self.brandIconId = brandIconId ?? SovereignBrainConfig.canonicalBrandIconId(kind: kind, providerOrId: provider)
        self.enabled = enabled; self.baseUrl = baseUrl; self.selectedModelId = selectedModelId
        self.models = models; self.capabilities = capabilities; self.accountSlots = accountSlots
        self.networkRoute = networkRoute; self.externalGuardrail = externalGuardrail
        self.installed = installed; self.loggedIn = loggedIn
    }

    public var effectiveKind: BrainEndpointKind {
        if kind == .externalAgent { return .externalAgent }
        if SovereignBrainConfig.isExternalAssistantIdentifier(provider)
            || SovereignBrainConfig.isExternalAssistantIdentifier(id)
            || SovereignBrainConfig.isExternalAssistantIdentifier(displayName) {
            return .externalAgent
        }
        return kind
    }

    public var isReadyLocal: Bool { effectiveKind == .localTool && enabled && installed && loggedIn }
    public var isConfiguredLocal: Bool { effectiveKind == .localTool && installed && loggedIn }
    public var isLocalOfflineCapable: Bool {
        effectiveKind == .localTool && (capabilities.contains("local") || models.contains { $0.capabilities.contains("local") })
    }
    public var selectedModel: BrainModelEntry? {
        if let sel = selectedModelId, let m = models.first(where: { $0.id == sel }) { return m }
        return models.first
    }
    public var supportsReasoning: Bool {
        if effectiveKind == .externalAgent { return false }
        if let m = selectedModel { return m.supportsReasoning }
        return true
    }
}

public struct SovereignBrainConfig: Sendable {
    public static let schemaVersion = "sovereign.brain.v1"
    public static let emptyColdStart = SovereignBrainConfig()

    public var schema: String
    public var revision: Int64
    public var primaryEndpointId: String?
    public var reasoningEffort: BrainReasoningEffort
    public var quotaFailoverEnabled: Bool
    public var scenarioSlots: [String: String]
    public var budgetEnabled: Bool
    public var budgetDailyUsdCap: Double?
    public var budgetAutoDegradeToLocal: Bool
    public var endpoints: [BrainEndpointEntry]
    public var updatedAtEpochMs: Int64

    public init(
        schema: String = SovereignBrainConfig.schemaVersion, revision: Int64 = 1,
        primaryEndpointId: String? = nil, reasoningEffort: BrainReasoningEffort = .auto,
        quotaFailoverEnabled: Bool = true, scenarioSlots: [String: String] = [:],
        budgetEnabled: Bool = false, budgetDailyUsdCap: Double? = nil, budgetAutoDegradeToLocal: Bool = true,
        endpoints: [BrainEndpointEntry] = [], updatedAtEpochMs: Int64 = 0
    ) {
        self.schema = schema.isEmpty ? Self.schemaVersion : schema; self.revision = revision
        self.primaryEndpointId = primaryEndpointId; self.reasoningEffort = reasoningEffort
        self.quotaFailoverEnabled = quotaFailoverEnabled; self.scenarioSlots = scenarioSlots
        self.budgetEnabled = budgetEnabled; self.budgetDailyUsdCap = budgetDailyUsdCap
        self.budgetAutoDegradeToLocal = budgetAutoDegradeToLocal
        self.endpoints = endpoints; self.updatedAtEpochMs = updatedAtEpochMs
    }

    public static let mcpServerConfigJson: String = """
    {
      "mcpServers": {
        "flx": {
          "command": "flxctl",
          "args": ["mcp"]
        }
      }
    }
    """

    public static let cliQuickCommands: String = "flxctl status\nflxctl nodes list\nflxctl config get"

    public static func isExternalAssistantIdentifier(_ raw: String) -> Bool {
        let s = _normKey(raw)
        if s.isEmpty { return false }
        let tokens = ["orca", "openclaw", "a2a", "emo-bot", "emo_bot", "external-bot", "external_bot"]
        if s == "mcp" || s.hasPrefix("mcp-") || s.hasPrefix("mcp_") || s.hasSuffix("-mcp") { return true }
        for tok in tokens where s == tok || s.contains(tok) { return true }
        return false
    }

    public var readyLocalTools: [BrainEndpointEntry] { endpoints.filter { $0.isReadyLocal } }
    public var configuredLocalTools: [BrainEndpointEntry] { endpoints.filter { $0.isConfiguredLocal } }
    public var cloudEndpoints: [BrainEndpointEntry] { endpoints.filter { $0.effectiveKind == .cloudApi } }
    public var externalAssistants: [BrainEndpointEntry] { endpoints.filter { $0.effectiveKind == .externalAgent } }
    public var primaryEligibleEndpoints: [BrainEndpointEntry] {
        readyLocalTools + cloudEndpoints.filter(\.enabled)
    }
    public var isColdStart: Bool { readyLocalTools.isEmpty && cloudEndpoints.filter(\.enabled).isEmpty && externalAssistants.isEmpty }
    public var primaryEndpoint: BrainEndpointEntry? {
        let eligible = primaryEligibleEndpoints
        if let pid = primaryEndpointId, let m = eligible.first(where: { $0.id == pid }) { return m }
        if let firstEligible = eligible.first { return firstEligible }
        let nonExternal = configuredLocalTools + cloudEndpoints
        if let pid = primaryEndpointId, let m = nonExternal.first(where: { $0.id == pid }) { return m }
        return nonExternal.first
    }
    public static func maskKeyHint(_ raw: String) -> String {
        let s = _flxTrim(raw)
        return s.count >= 8 ? "•••• \(s.suffix(4))" : (s.isEmpty ? "" : "••••")
    }

    public static func defaultCloudEndpointUrl(for provider: String) -> String? {
        switch _normKey(provider) {
        case "gemini": return "https://generativelanguage.googleapis.com"
        case "openai": return "https://api.openai.com/v1"
        case "qwen": return "https://dashscope.aliyuncs.com/compatible-mode/v1"
        case "deepseek": return "https://api.deepseek.com"
        case "doubao": return "https://ark.cn-beijing.volces.com/api/v3"
        case "anthropic": return "https://api.anthropic.com"
        default: return nil
        }
    }

    @inline(never)
    public static func canonicalBrandIconId(kind: BrainEndpointKind, providerOrId: String) -> String? {
        let n = _normKey(providerOrId)
        if n == "claude" { return kind == .localTool ? "claudecode" : "claude" }
        if n == "gemini" || n == "gemini-live" { return kind == .localTool ? "geminicli" : "gemini" }
        let table = "agy=antigravity,antigravity=antigravity,claudecode=claudecode,codex=codex,geminicli=geminicli,opencode=opencode,cursor=cursor,ollama=ollama,lmstudio=lmstudio,apple=apple,apple-mlx=apple,omlx=omlx,mlx=omlx,mlx-local=omlx,openai=openai,openai-realtime=openai,qwen=qwen,qwen-omni-realtime=qwen,deepseek=deepseek,doubao=doubao,doubao-rtc=doubao,anthropic=anthropic,openclaw=openclaw,mcp=mcp,github-copilot=githubcopilot,githubcopilot=githubcopilot"
        for pair in table.split(separator: ",") {
            if let eq = pair.firstIndex(of: "="), pair[..<eq] == n {
                return String(pair[pair.index(after: eq)...])
            }
        }
        return nil
    }
}

public enum BrainShareTarget: String, Equatable, Sendable {
    case myDevices = "my_devices", wearables = "wearables", others = "others"
    public static let maxLeaseTtlHours: Int = 24
    public static func expiryHours(forIndex i: Int) -> Int { i == 0 ? 1 : (i == 1 ? 6 : 24) }
    public var daemonLeaseKind: String {
        self == .myDevices ? "own_device_proxy" : (self == .wearables ? "wearable_relay" : "pure_inference_sandbox")
    }
}

public struct BrainSyncStatusView: Sendable {
    public var syncEpoch: UInt64
    public var activeDevices: Int
    public var revokedDevices: Int
    public var wearableDevices: Int
    public var activeLeases: Int
    public var revokedLeases: Int
    public var oriCrdtEpoch: UInt64
    public var revokedDeviceIds: [String]
}

public struct BrainLeaseIssuedView: Sendable, CustomDebugStringConvertible, CustomStringConvertible {
    public let leaseId: String
    public let kind: String
    public let subjectId: String
    public let pureInferenceNoTools: Bool
    public let zeroKeyOnly: Bool
    public let maxCalls: UInt32
    public let remainingCalls: UInt32
    public let expiresAtMs: UInt64
    public let tokenFingerprint: String
    public let oneTimeToken: String
    public var revoked: Bool

    public var redactedCodePreview: String {
        let p = String(tokenFingerprint.prefix(12))
        return p.isEmpty ? "flx-pass-[REDACTED]" : "flx-pass-\(p)"
    }
    public var description: String { "BrainLeaseIssuedView(\(leaseId), \(kind), token:[REDACTED])" }
    public var debugDescription: String { description }
}

public struct BrainRouteDecisionView: Sendable {
    public let target: String
    public let region: String
    public let selectedOutbound: String?
    public let blocked: Bool
}

public final class Wave48BrainState: @unchecked Sendable, CustomDebugStringConvertible, CustomStringConvertible {
    internal var onChange: (() -> Void)?
    public func notifyChange() { onChange?() }
    public var description: String { "Wave48BrainState(tab: \(activeTab), provider: \(activeCloudProvider), key: [REDACTED])" }
    public var debugDescription: String { description }

    public var config: SovereignBrainConfig = .emptyColdStart
    public var syncStatus: BrainSyncStatusView?
    public var lastIssuedLease: BrainLeaseIssuedView?
    public var lastRouteDecision: BrainRouteDecisionView?
    public var isShareModalPresented: Bool = false
    public var shareTargetEndpointId: String?
    public var isMutatingShare: Bool = false
    public var shareError: String?
    public var shareNotice: String?
    public var cloudNotice: String?
    public var activeTab: Int = 0
    public var addModelExpanded: Bool = false
    public var exposeJsonExpanded: Bool = false
    public var mcpCopiedNotice: Bool = false
    public var cliCopiedNotice: Bool = false
    public var aiRequiredNoticeVisible: Bool = false
    public var expandedToolId: String? = nil
    public var uninstalledExpanded: Bool = false
    public var activeCloudProvider: String = "gemini"
    public var cloudKeyInput: String = ""
    public var cloudBaseUrlInput: String = ""
    public var customAddressExpanded: Bool = false
    public var cloudSearch: String = ""
    public var sortByFastest: Bool = false
    public var sceneExpanded: Bool = false
    public var shareStep: Int = 1
    public var shareTarget: BrainShareTarget = .others
    public var shareExpiryIndex: Int = 2
    public var wearableDeviceIdInput: String = ""
    public var wearableParentDeviceIdInput: String = ""
    public var lostDeviceIdInput: String = ""
    public var addModalCategory: Int = 0
    public var addDisplayNameInput: String = ""
    public var addManualModelInput: String = ""
    public var addSelectedModelId: String = ""
    public var addSetAsPrimary: Bool = false
    public var addFetchedModels: [BrainModelEntry] = []
    public var isFetchingModels: Bool = false
    public var probingEndpointIds: Set<String> = []
    public var editingEndpointId: String? = nil
    public var editDisplayNameInput: String = ""
    public var editBaseUrlInput: String = ""
    public var editModelIdInput: String = ""
    public var editApiKeyInput: String = ""
    public var editRoute: BrainNetworkRoute = .followFlxSmart
    public var editGuardrail: BrainExternalGuardrail = .readOnlyQa
    public var editEnabled: Bool = true
    public var newSlotEndpointId: String? = nil
    public var newSlotLabelInput: String = ""
    public var newSlotSecretInput: String = ""
    public var newExternalNameInput: String = ""
    public var newExternalProviderInput: String = "orca"
    public var newExternalGuardrail: BrainExternalGuardrail = .readOnlyQa
    public var pendingDeleteEndpointId: String? = nil
    public var isScanningLocal: Bool = false
    public init() {}
}
