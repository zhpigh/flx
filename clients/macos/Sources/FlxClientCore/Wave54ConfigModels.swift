// SPDX-License-Identifier: Apache-2.0

import Darwin
import Foundation

public enum IcebergTier: String, FlxDecodeOnlyModel, Equatable, Sendable { case L1, L2, L3 }

public enum IcebergRiskLevel: String, FlxDecodeOnlyModel, Equatable, Comparable, Sendable {
    case R0, R1, R2, R3
    private var rank: Int { self == .R0 ? 0 : (self == .R1 ? 1 : (self == .R2 ? 2 : 3)) }
    public static func < (lhs: Self, rhs: Self) -> Bool { lhs.rank < rhs.rank }
}

public enum IcebergValueType: String, FlxDecodeOnlyModel, Equatable, Sendable {
    case bool, int, float, string, `enum`, stringList = "string_list", json
}

public enum IcebergActorKind: String, FlxDecodeOnlyModel, Equatable, Sendable { case human, ai, system }

public enum IcebergAuditStatus: String, FlxDecodeOnlyModel, Equatable, Sendable {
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

public struct IcebergCapabilitySpec: FlxJsonDecodable, Identifiable, FlxTestEquatable {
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

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        key = d.reqStr("key"); domain = d.reqStr("domain"); kind = d.str("kind", "config")
        tier = d.reqEnum("tier", IcebergTier.self, .L3); valueType = d.reqEnum("value_type", IcebergValueType.self, .string)
        enumValues = d.arr("enum_values"); min = d.optDbl("min"); max = d.optDbl("max")
        defaultValue = d.reqJson("default"); defaultRationale = d.str("default_rationale")
        applyMode = d.str("apply_mode", "instant"); restartReason = d.optStr("restart_reason")
        riskLevel = d.reqEnum("risk_level", IcebergRiskLevel.self, .R0); confirmWindowSec = d.u32("confirm_window_sec")
        labelKey = d.optStr("label_key") ?? "flx.cfg.\(key).label"
        descKey = d.optStr("desc_key") ?? "flx.cfg.\(key).desc"
        keywords = d.arr("keywords"); sensitive = d.flag("sensitive")
        guard d.ok else { return nil }
    }
}

public struct IcebergOverrideMeta: FlxJsonDecodable, FlxTestEquatable {
    public let value: JSONValue
    public let updatedBy: String
    public let reason: String
    public let updatedAtMs: UInt64
    public let txId: String

    public init(value: JSONValue, updatedBy: String, reason: String, updatedAtMs: UInt64, txId: String) {
        self.value = value; self.updatedBy = updatedBy; self.reason = reason
        self.updatedAtMs = updatedAtMs; self.txId = txId
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        value = d.reqJson("value"); updatedBy = d.reqStr("updated_by"); reason = d.reqStr("reason")
        updatedAtMs = d.reqU64("updated_at_ms"); txId = d.reqStr("tx_id")
        guard d.ok else { return nil }
    }

    public var actorKind: IcebergActorKind {
        let low = _flxLow(updatedBy)
        if low.hasPrefix("ai") { return .ai }
        if low.hasPrefix("system") { return .system }
        return .human
    }
}

public struct IcebergPendingDeadMan: FlxJsonDecodable, FlxTestEquatable {
    public let txId: String; public let deadlineMs: UInt64; public let confirmWindowSec: UInt32
    public let keys: [String]; public let summary: String

    public init(txId: String, deadlineMs: UInt64, confirmWindowSec: UInt32, keys: [String], summary: String) {
        self.txId = txId; self.deadlineMs = deadlineMs; self.confirmWindowSec = confirmWindowSec
        self.keys = keys; self.summary = summary
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        txId = d.reqStr("tx_id"); deadlineMs = d.reqU64("deadline_ms")
        confirmWindowSec = d.reqU32("confirm_window_sec"); keys = d.reqArr("keys"); summary = d.reqStr("summary")
        guard d.ok else { return nil }
    }
}

public struct IcebergUndoToast: FlxJsonDecodable, FlxTestEquatable {
    public let txId: String; public let summary: String; public let createdAtMs: UInt64; public let expiresAtMs: UInt64

    public init(txId: String, summary: String, createdAtMs: UInt64, expiresAtMs: UInt64) {
        self.txId = txId; self.summary = summary; self.createdAtMs = createdAtMs; self.expiresAtMs = expiresAtMs
    }

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        txId = d.reqStr("tx_id"); summary = d.reqStr("summary")
        createdAtMs = d.reqU64("created_at_ms"); expiresAtMs = d.reqU64("expires_at_ms")
        guard d.ok else { return nil }
    }
}

public struct IcebergApplyReceipt: FlxJsonDecodable, FlxTestEquatable {
    public let txId: String; public let traceId: String; public let version: UInt64
    public let applyMode: String; public let highestRisk: IcebergRiskLevel; public let latencyMs: Double
    public let changedKeys: [String]; public let deadman: IcebergPendingDeadMan?
    public let undoToast: IcebergUndoToast?; public let ttlExpiresAtMs: UInt64?; public let summary: String

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        txId = d.reqStr("tx_id"); traceId = d.reqStr("trace_id"); version = d.reqU64("version")
        applyMode = d.reqStr("apply_mode"); highestRisk = d.reqEnum("highest_risk", IcebergRiskLevel.self, .R0)
        latencyMs = d.reqDbl("latency_ms"); changedKeys = d.reqArr("changed_keys")
        deadman = d.optObj("deadman", IcebergPendingDeadMan.self)
        undoToast = d.optObj("undo_toast", IcebergUndoToast.self)
        ttlExpiresAtMs = d.optU64("ttl_expires_at_ms"); summary = d.reqStr("summary")
        guard d.ok else { return nil }
    }
}

#if !FLX_LEAN_RELEASE
public struct IcebergUndoReceipt: FlxJsonDecodable, FlxTestEquatable {
    public let undoTxId: String; public let targetTxId: String; public let restoredKeys: [String]
    public let version: UInt64; public let latencyMs: Double; public let isTimeMachine: Bool

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        undoTxId = d.reqStr("undo_tx_id"); targetTxId = d.reqStr("target_tx_id"); restoredKeys = d.reqArr("restored_keys")
        version = d.reqU64("version"); latencyMs = d.reqDbl("latency_ms"); isTimeMachine = d.reqBool("is_time_machine")
        guard d.ok else { return nil }
    }
}
#endif

public struct IcebergPreviewDiffItem: FlxJsonDecodable, Identifiable, FlxTestEquatable {
    public var id: String { key }
    public let key: String; public let labelKey: String; public let kind: String
    public let riskLevel: IcebergRiskLevel; public let highlighted: Bool; public let applyMode: String
    public let confirmWindowSec: UInt32; public let before: JSONValue; public let after: JSONValue
    public let reversible: Bool; public let summary: String

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        key = d.reqStr("key"); labelKey = d.reqStr("label_key"); kind = d.reqStr("kind")
        riskLevel = d.reqEnum("risk_level", IcebergRiskLevel.self, .R0); highlighted = d.reqBool("highlighted")
        applyMode = d.reqStr("apply_mode"); confirmWindowSec = d.reqU32("confirm_window_sec")
        before = d.reqJson("before"); after = d.reqJson("after")
        reversible = d.reqBool("reversible"); summary = d.reqStr("summary")
        guard d.ok else { return nil }
    }
}

public struct IcebergPreviewBatch: FlxJsonDecodable, FlxTestEquatable {
    public let app: String; public let opsHash: String; public let highestRisk: IcebergRiskLevel
    public let effectiveApplyMode: String; public let requiresConfirmation: Bool
    public let deadmanConfirmWindowSec: UInt32; public let reversible: Bool
    public let highlightedCount: Int; public let humanSummary: String; public let items: [IcebergPreviewDiffItem]

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        app = d.reqStr("app"); opsHash = d.reqStr("ops_hash"); highestRisk = d.reqEnum("highest_risk", IcebergRiskLevel.self, .R0)
        effectiveApplyMode = d.reqStr("effective_apply_mode"); requiresConfirmation = d.reqBool("requires_confirmation")
        deadmanConfirmWindowSec = d.reqU32("deadman_confirm_window_sec"); reversible = d.reqBool("reversible")
        highlightedCount = d.reqInt("highlighted_count"); humanSummary = d.reqStr("human_summary")
        items = d.reqList("items", IcebergPreviewDiffItem.self)
        guard d.ok else { return nil }
    }
}

public struct IcebergConfirmToken: FlxJsonDecodable, FlxTestEquatable {
    public let token: String; public let opsHash: String; public let risk: IcebergRiskLevel
    public let issuedAtMs: UInt64; public let expiresAtMs: UInt64

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        token = d.reqStr("token"); opsHash = d.reqStr("ops_hash"); risk = d.reqEnum("risk", IcebergRiskLevel.self, .R0)
        issuedAtMs = d.reqU64("issued_at_ms"); expiresAtMs = d.reqU64("expires_at_ms")
        guard d.ok else { return nil }
    }
}

public struct IcebergAuditEntry: FlxJsonDecodable, Identifiable, FlxTestEquatable {
    public let ts: UInt64; public let id: String; public let app: String
    public let actorKind: IcebergActorKind; public let actorDetail: String; public let kind: String
    public let action: String; public let summary: String; public let risk: IcebergRiskLevel
    public let approval: String; public let before: JSONValue; public let after: JSONValue
    public let status: IcebergAuditStatus; public let latencyMs: Double; public let reversible: Bool
    public let traceId: String; public let restoreTo: String?

    public init?(json: JSONValue) {
        guard var d = FlxJsonBox(json) else { return nil }
        ts = d.reqU64("ts"); id = d.reqStr("id"); app = d.reqStr("app")
        actorKind = d.reqEnum("actor_kind", IcebergActorKind.self, .human); actorDetail = d.reqStr("actor_detail")
        kind = d.reqStr("kind"); action = d.reqStr("action"); summary = d.reqStr("summary")
        risk = d.reqEnum("risk", IcebergRiskLevel.self, .R0); approval = d.reqStr("approval")
        before = d.reqJson("before"); after = d.reqJson("after")
        status = d.reqEnum("status", IcebergAuditStatus.self, .ok); latencyMs = d.reqDbl("latency_ms")
        reversible = d.reqBool("reversible"); traceId = d.reqStr("trace_id"); restoreTo = d.optStr("restore_to")
        guard d.ok else { return nil }
    }
    #if !FLX_LEAN_RELEASE
    public init(
        ts: UInt64, id: String, app: String, actorKind: IcebergActorKind, actorDetail: String, kind: String,
        action: String, summary: String, risk: IcebergRiskLevel, approval: String, before: JSONValue, after: JSONValue,
        status: IcebergAuditStatus, latencyMs: Double, reversible: Bool, traceId: String, restoreTo: String?
    ) {
        self.ts = ts; self.id = id; self.app = app; self.actorKind = actorKind; self.actorDetail = actorDetail
        self.kind = kind; self.action = action; self.summary = summary; self.risk = risk; self.approval = approval
        self.before = before; self.after = after; self.status = status; self.latencyMs = latencyMs
        self.reversible = reversible; self.traceId = traceId; self.restoreTo = restoreTo
    }
    enum CodingKeys: String, CodingKey {
        case ts, id, app, actorKind = "actor_kind", actorDetail = "actor_detail"
        case kind, action, summary, risk, approval, before, after, status
        case latencyMs = "latency_ms", reversible, traceId = "trace_id", restoreTo = "restore_to"
    }
    #endif
}
#if !FLX_LEAN_RELEASE
extension IcebergAuditEntry: Encodable {}
#endif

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
    private var _b: UInt32 = 0
    @inline(__always) private func _g(_ i: UInt32) -> Bool { (_b & (1 << i)) != 0 }
    @inline(__always) private func _s(_ i: UInt32, _ v: Bool) { if v { _b |= (1 << i) } else { _b &= ~(1 << i) } }

    public var configPath: String = SovereignPrefsStore.defaultFileURL.path
    public var auditPath: String = SovereignJsonFileChannel.defaultSovereignRootURL.appendingPathComponent("apps/flx/audit.jsonl").path
    public var specs: [IcebergCapabilitySpec] = IcebergBuiltinSchema.flxSpecs
    public var effective: [String: JSONValue] = IcebergBuiltinSchema.defaultEffective
    public var overrides: [String: IcebergOverrideMeta] = [:]
    public var auditEntries: [IcebergAuditEntry] = []
    public var activeSettingsSection: SettingsSection = .general
    public var isSettingsWindowPresented: Bool { get { _g(0) } set { _s(0, newValue) } }
    public var settingsWindowOpenNonce: UInt64 = 0
    public var onOpenSettingsWindow: (@MainActor () -> Void)? = nil

    public var isCommandPalettePresented: Bool { get { _g(1) } set { _s(1, newValue) } }
    public var paletteQuery: String = ""
    public var paletteSelectedIndex: Int = 0
    public var paletteExpandedKey: String? = nil
    public var paletteEditBuffer: String = ""
    public var paletteAiNotice: String? = nil
    public var recentPaletteIds: [String] = []

    public var activeConfirmPrompt: IcebergConfirmPrompt? = nil
    public var r3CooldownRemaining: Int = 0
    public var r3PhraseInput: String = ""
    public var isMutatingConfig: Bool { get { _g(2) } set { _s(2, newValue) } }

    public var activeDeadMan: IcebergPendingDeadMan? = nil
    public var deadManRemainingSec: Int = 0
    public var deadManStatusNotice: String? = nil

    public var activeUndoToast: IcebergUndoToast? = nil
    public var undoToastRemainingSec: Int = 0
    public var undoToastHovered: Bool { get { _g(3) } set { _s(3, newValue) } }

    public var appliedIndicatorKey: String? = nil
    public var lastErrorBanner: String? = nil
    public var prefsSyncConfirmVisible: Bool { get { _g(4) } set { _s(4, newValue) } }
    public var prefsSyncNotice: String? = nil
    public var isAuditPanelExpanded: Bool { get { _g(5) } set { _s(5, newValue) } }
    public var auditFilter: IcebergAuditFilterKind = .all
    public var auditSearchQuery: String = ""
    public var expandedAuditEntryId: String? = nil
    public var cliCopiedNotice: Bool { get { _g(6) } set { _s(6, newValue) } }
    public var exportAuditNotice: String? = nil

    internal var deadManTimerTask: Task<Void, Never>?
    internal var undoToastTimerTask: Task<Void, Never>?
    internal var r3CooldownTask: Task<Void, Never>?
    internal var appliedBadgeTask: Task<Void, Never>?

    public var hasCustomizedOverrides: Bool { !overrides.isEmpty }
    public var customizedCount: Int { overrides.count }
    public var visibleSettingsSections: [SettingsSection] { SettingsSection.allCases }
    public func reconcileActiveSettingsSection() {}
    public init() {}
    deinit {
        deadManTimerTask?.cancel(); undoToastTimerTask?.cancel()
        r3CooldownTask?.cancel(); appliedBadgeTask?.cancel()
    }

    /// Resolve Finder reveal target for `configPath`: existing regular file, or parent dir (created `0700` if missing); symlinks fail closed (`nil`).
    public static func resolveConfigRevealTarget(path rawPath: String) -> (path: String, isFile: Bool)? {
        let trimmed = _flxTrim(rawPath)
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
