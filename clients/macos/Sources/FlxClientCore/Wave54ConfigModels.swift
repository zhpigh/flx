// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

public enum IcebergTier: String, Codable, Equatable, Sendable { case L1, L2, L3 }

public enum IcebergRiskLevel: String, Codable, Equatable, Comparable, Sendable {
    case R0, R1, R2, R3
    private var rank: Int { self == .R0 ? 0 : (self == .R1 ? 1 : (self == .R2 ? 2 : 3)) }
    public static func < (lhs: Self, rhs: Self) -> Bool { lhs.rank < rhs.rank }
}

public enum IcebergValueType: String, Codable, Equatable, Sendable {
    case bool, int, float, string, `enum`, stringList = "string_list", json
}

public enum IcebergActorKind: String, Codable, Equatable, Sendable { case human, ai, system }

public enum IcebergAuditStatus: String, Codable, Equatable, Sendable {
    case ok, denied, failed, rolledBack = "rolled_back"
}

public enum IcebergAuditFilterKind: String, CaseIterable, Equatable, Sendable {
    case all, ai, human, highRisk, failed
    public var labelKey: String {
        switch self {
        case .all: return "iceberg.log.filter_all"
        case .ai: return "iceberg.log.filter_ai"
        case .human: return "iceberg.log.filter_human"
        case .highRisk: return "iceberg.log.filter_high"
        case .failed: return "iceberg.log.filter_failed"
        }
    }
}

public struct IcebergConfigOp: FlxTestEquatable {
    public let op: String
    public let key: String
    public let value: JSONValue?

    public static func set(_ key: String, value: JSONValue) -> Self { Self(op: "set", key: key, value: value) }
    public static func reset(_ key: String) -> Self { Self(op: "reset", key: key, value: nil) }

    public var jsonValue: JSONValue {
        var d: [String: JSONValue] = ["op": .string(op), "key": .string(key)]
        if let value { d["value"] = value }
        return .object(d)
    }
}

public struct IcebergCapabilitySpec: FlxDecodeOnlyModel, Identifiable, FlxTestEquatable {
    public var id: String { key }
    public let key: String
    public let domain: String
    public let kind: String
    public let tier: IcebergTier
    public let valueType: IcebergValueType
    public let enumValues: [String]
    public let min: Double?
    public let max: Double?
    public let defaultValue: JSONValue
    public let defaultRationale: String
    public let applyMode: String
    public let restartReason: String?
    public let riskLevel: IcebergRiskLevel
    public let confirmWindowSec: UInt32
    public let labelKey: String
    public let descKey: String
    public let keywords: [String]
    public let sensitive: Bool

    public init(
        key: String, domain: String, kind: String = "config", tier: IcebergTier, valueType: IcebergValueType,
        enumValues: [String] = [], min: Double? = nil, max: Double? = nil, defaultValue: JSONValue,
        defaultRationale: String = "", applyMode: String = "instant", restartReason: String? = nil,
        riskLevel: IcebergRiskLevel, confirmWindowSec: UInt32 = 0, labelKey: String, descKey: String,
        keywords: [String], sensitive: Bool = false
    ) {
        self.key = key; self.domain = domain; self.kind = kind; self.tier = tier; self.valueType = valueType
        self.enumValues = enumValues; self.min = min; self.max = max; self.defaultValue = defaultValue
        self.defaultRationale = defaultRationale; self.applyMode = applyMode; self.restartReason = restartReason
        self.riskLevel = riskLevel; self.confirmWindowSec = confirmWindowSec; self.labelKey = labelKey
        self.descKey = descKey; self.keywords = keywords; self.sensitive = sensitive
    }

    enum CodingKeys: String, CodingKey {
        case key, domain, kind, tier, valueType = "value_type", enumValues = "enum_values"
        case min, max, defaultValue = "default", defaultRationale = "default_rationale"
        case applyMode = "apply_mode", restartReason = "restart_reason", riskLevel = "risk_level"
        case confirmWindowSec = "confirm_window_sec", labelKey = "label_key", descKey = "desc_key"
        case keywords, sensitive
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        key = try c.decode(String.self, forKey: .key)
        domain = try c.decode(String.self, forKey: .domain)
        kind = (try? c.decode(String.self, forKey: .kind)) ?? "config"
        tier = try c.decode(IcebergTier.self, forKey: .tier)
        valueType = try c.decode(IcebergValueType.self, forKey: .valueType)
        enumValues = (try? c.decode([String].self, forKey: .enumValues)) ?? []
        min = try? c.decode(Double.self, forKey: .min)
        max = try? c.decode(Double.self, forKey: .max)
        defaultValue = try c.decode(JSONValue.self, forKey: .defaultValue)
        defaultRationale = (try? c.decode(String.self, forKey: .defaultRationale)) ?? ""
        applyMode = (try? c.decode(String.self, forKey: .applyMode)) ?? "instant"
        restartReason = try? c.decode(String.self, forKey: .restartReason)
        riskLevel = try c.decode(IcebergRiskLevel.self, forKey: .riskLevel)
        confirmWindowSec = (try? c.decode(UInt32.self, forKey: .confirmWindowSec)) ?? 0
        labelKey = (try? c.decode(String.self, forKey: .labelKey)) ?? "flx.cfg.\(key).label"
        descKey = (try? c.decode(String.self, forKey: .descKey)) ?? "flx.cfg.\(key).desc"
        keywords = (try? c.decode([String].self, forKey: .keywords)) ?? []
        sensitive = (try? c.decode(Bool.self, forKey: .sensitive)) ?? false
    }
}

public struct IcebergOverrideMeta: FlxDecodeOnlyModel, FlxTestEquatable {
    public let value: JSONValue
    public let updatedBy: String
    public let reason: String
    public let updatedAtMs: UInt64
    public let txId: String

    enum CodingKeys: String, CodingKey {
        case value, updatedBy = "updated_by", reason, updatedAtMs = "updated_at_ms", txId = "tx_id"
    }

    public init(value: JSONValue, updatedBy: String, reason: String, updatedAtMs: UInt64, txId: String) {
        self.value = value; self.updatedBy = updatedBy; self.reason = reason
        self.updatedAtMs = updatedAtMs; self.txId = txId
    }

    public var actorKind: IcebergActorKind {
        let low = updatedBy.lowercased()
        if low.hasPrefix("ai") { return .ai }
        if low.hasPrefix("system") { return .system }
        return .human
    }
}

public struct IcebergPendingDeadMan: Codable, Equatable, Sendable {
    public let txId: String
    public let deadlineMs: UInt64
    public let confirmWindowSec: UInt32
    public let keys: [String]
    public let summary: String

    enum CodingKeys: String, CodingKey {
        case txId = "tx_id", deadlineMs = "deadline_ms", confirmWindowSec = "confirm_window_sec", keys, summary
    }

    public init(txId: String, deadlineMs: UInt64, confirmWindowSec: UInt32, keys: [String], summary: String) {
        self.txId = txId; self.deadlineMs = deadlineMs; self.confirmWindowSec = confirmWindowSec
        self.keys = keys; self.summary = summary
    }
}

public struct IcebergUndoToast: Codable, Equatable, Sendable {
    public let txId: String
    public let summary: String
    public let createdAtMs: UInt64
    public let expiresAtMs: UInt64

    enum CodingKeys: String, CodingKey {
        case txId = "tx_id", summary, createdAtMs = "created_at_ms", expiresAtMs = "expires_at_ms"
    }

    public init(txId: String, summary: String, createdAtMs: UInt64, expiresAtMs: UInt64) {
        self.txId = txId; self.summary = summary; self.createdAtMs = createdAtMs; self.expiresAtMs = expiresAtMs
    }
}

public struct IcebergApplyReceipt: Codable, Equatable, Sendable {
    public let txId: String
    public let traceId: String
    public let version: UInt64
    public let applyMode: String
    public let highestRisk: IcebergRiskLevel
    public let latencyMs: Double
    public let changedKeys: [String]
    public let deadman: IcebergPendingDeadMan?
    public let undoToast: IcebergUndoToast?
    public let ttlExpiresAtMs: UInt64?
    public let summary: String

    enum CodingKeys: String, CodingKey {
        case txId = "tx_id", traceId = "trace_id", version, applyMode = "apply_mode"
        case highestRisk = "highest_risk", latencyMs = "latency_ms", changedKeys = "changed_keys"
        case deadman, undoToast = "undo_toast", ttlExpiresAtMs = "ttl_expires_at_ms", summary
    }
}

public struct IcebergUndoReceipt: Codable, Equatable, Sendable {
    public let undoTxId: String
    public let targetTxId: String
    public let restoredKeys: [String]
    public let version: UInt64
    public let latencyMs: Double
    public let isTimeMachine: Bool

    enum CodingKeys: String, CodingKey {
        case undoTxId = "undo_tx_id", targetTxId = "target_tx_id", restoredKeys = "restored_keys"
        case version, latencyMs = "latency_ms", isTimeMachine = "is_time_machine"
    }
}

public struct IcebergPreviewDiffItem: FlxDecodeOnlyModel, Identifiable, FlxTestEquatable {
    public var id: String { key }
    public let key: String
    public let labelKey: String
    public let kind: String
    public let riskLevel: IcebergRiskLevel
    public let highlighted: Bool
    public let applyMode: String
    public let confirmWindowSec: UInt32
    public let before: JSONValue
    public let after: JSONValue
    public let reversible: Bool
    public let summary: String

    enum CodingKeys: String, CodingKey {
        case key, labelKey = "label_key", kind, riskLevel = "risk_level", highlighted
        case applyMode = "apply_mode", confirmWindowSec = "confirm_window_sec"
        case before, after, reversible, summary
    }
}

public struct IcebergPreviewBatch: FlxDecodeOnlyModel, FlxTestEquatable {
    public let app: String
    public let opsHash: String
    public let highestRisk: IcebergRiskLevel
    public let effectiveApplyMode: String
    public let requiresConfirmation: Bool
    public let deadmanConfirmWindowSec: UInt32
    public let reversible: Bool
    public let highlightedCount: Int
    public let humanSummary: String
    public let items: [IcebergPreviewDiffItem]

    enum CodingKeys: String, CodingKey {
        case app, opsHash = "ops_hash", highestRisk = "highest_risk"
        case effectiveApplyMode = "effective_apply_mode", requiresConfirmation = "requires_confirmation"
        case deadmanConfirmWindowSec = "deadman_confirm_window_sec", reversible
        case highlightedCount = "highlighted_count", humanSummary = "human_summary", items
    }
}

public struct IcebergConfirmToken: Codable, Equatable, Sendable {
    public let token: String
    public let opsHash: String
    public let risk: IcebergRiskLevel
    public let issuedAtMs: UInt64
    public let expiresAtMs: UInt64

    enum CodingKeys: String, CodingKey {
        case token, opsHash = "ops_hash", risk, issuedAtMs = "issued_at_ms", expiresAtMs = "expires_at_ms"
    }
}

public struct IcebergAuditEntry: FlxDecodeOnlyModel, Identifiable, FlxTestEquatable {
    public let ts: UInt64
    public let id: String
    public let app: String
    public let actorKind: IcebergActorKind
    public let actorDetail: String
    public let kind: String
    public let action: String
    public let summary: String
    public let risk: IcebergRiskLevel
    public let approval: String
    public let before: JSONValue
    public let after: JSONValue
    public let status: IcebergAuditStatus
    public let latencyMs: Double
    public let reversible: Bool
    public let traceId: String
    public let restoreTo: String?

    enum CodingKeys: String, CodingKey {
        case ts, id, app, actorKind = "actor_kind", actorDetail = "actor_detail"
        case kind, action, summary, risk, approval, before, after, status
        case latencyMs = "latency_ms", reversible, traceId = "trace_id", restoreTo = "restore_to"
    }
}

public enum IcebergPendingAction: FlxTestEquatable {
    case set(ops: [IcebergConfigOp], reason: String, ttlSec: UInt64?)
    case reset(keys: [String]?, reason: String)
    case undo(txId: String)
    case rollback(txId: String)
}

public struct IcebergConfirmPrompt: FlxTestEquatable {
    public let opsHash: String
    public let risk: IcebergRiskLevel
    public let preview: IcebergPreviewBatch?
    public let reasonText: String
    public let pendingAction: IcebergPendingAction
    public let isAiInitiated: Bool
}

public enum IcebergPaletteEntryKind: FlxTestEquatable {
    case setting(IcebergCapabilitySpec)
    case quickAction(id: String, icon: String, titleKey: String, subtitleKey: String)
}

public struct IcebergPaletteEntry: Identifiable, FlxTestEquatable {
    public let id: String
    public let kind: IcebergPaletteEntryKind
    public let keywords: [String]
}

/// Compact mutable state container for Wave 54B `sovereign.dual-iceberg.v1` UI (mirrors `Wave48BrainState`).
public final class Wave54ConfigState: @unchecked Sendable {
    internal var onChange: (() -> Void)?
    public func notifyChange() { onChange?() }

    public var configPath: String = SovereignPrefsStore.defaultFileURL.path
    public var auditPath: String = SovereignJsonFileChannel.defaultSovereignRootURL.appendingPathComponent("apps/flx/audit.jsonl").path
    public var specs: [IcebergCapabilitySpec] = IcebergBuiltinSchema.flxSpecs
    public var effective: [String: JSONValue] = IcebergBuiltinSchema.defaultEffective
    public var overrides: [String: IcebergOverrideMeta] = [:]
    public var auditEntries: [IcebergAuditEntry] = []
    public var activeSettingsSection: SettingsSection = .general

    public var isCommandPalettePresented: Bool = false
    public var paletteQuery: String = ""
    public var paletteSelectedIndex: Int = 0
    public var paletteExpandedKey: String? = nil
    public var paletteEditBuffer: String = ""
    public var paletteAiNotice: String? = nil
    public var recentPaletteIds: [String] = []

    public var activeConfirmPrompt: IcebergConfirmPrompt? = nil
    public var r3CooldownRemaining: Int = 0
    public var r3PhraseInput: String = ""
    public var isMutatingConfig: Bool = false

    public var activeDeadMan: IcebergPendingDeadMan? = nil
    public var deadManRemainingSec: Int = 0
    public var deadManStatusNotice: String? = nil

    public var activeUndoToast: IcebergUndoToast? = nil
    public var undoToastRemainingSec: Int = 0
    public var undoToastHovered: Bool = false

    public var appliedIndicatorKey: String? = nil
    public var lastErrorBanner: String? = nil
    public var prefsSyncConfirmVisible: Bool = false
    public var prefsSyncNotice: String? = nil
    public var isAuditPanelExpanded: Bool = false
    public var auditFilter: IcebergAuditFilterKind = .all
    public var auditSearchQuery: String = ""
    public var expandedAuditEntryId: String? = nil
    public var cliCopiedNotice: Bool = false
    public var exportAuditNotice: String? = nil

    internal var deadManTimerTask: Task<Void, Never>?
    internal var undoToastTimerTask: Task<Void, Never>?
    internal var r3CooldownTask: Task<Void, Never>?
    internal var appliedBadgeTask: Task<Void, Never>?

    public var hasCustomizedOverrides: Bool { !overrides.isEmpty }
    public var customizedCount: Int { overrides.count }
    public var visibleSettingsSections: [SettingsSection] {
        hasCustomizedOverrides ? SettingsSection.allCases : SettingsSection.allCases.filter { $0 != .customized }
    }
    public func reconcileActiveSettingsSection() {
        if activeSettingsSection == .customized && !hasCustomizedOverrides { activeSettingsSection = .general }
    }
    public init() {}
    deinit {
        deadManTimerTask?.cancel(); undoToastTimerTask?.cancel()
        r3CooldownTask?.cancel(); appliedBadgeTask?.cancel()
    }

    /// Resolve Finder reveal target for `configPath`: existing regular file, or parent dir (created `0700` if missing); symlinks fail closed (`nil`).
    public static func resolveConfigRevealTarget(path rawPath: String) -> (path: String, isFile: Bool)? {
        let trimmed = rawPath.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let fileURL = URL(fileURLWithPath: trimmed, isDirectory: false)
        var st = stat()
        if Darwin.lstat(fileURL.path, &st) == 0 {
            let kind = st.st_mode & S_IFMT
            return kind == S_IFREG ? (fileURL.path, true) : (kind == S_IFDIR ? (fileURL.path, false) : nil)
        }
        let parentURL = fileURL.deletingLastPathComponent()
        var pst = stat()
        if Darwin.lstat(parentURL.path, &pst) == 0 {
            return (pst.st_mode & S_IFMT) == S_IFDIR ? (parentURL.path, false) : nil
        }
        guard (try? FileManager.default.createDirectory(at: parentURL, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])) != nil else { return nil }
        _ = Darwin.chmod(parentURL.path, 0o700)
        return (Darwin.lstat(parentURL.path, &pst) == 0 && (pst.st_mode & S_IFMT) == S_IFDIR) ? (parentURL.path, false) : nil
    }
}
