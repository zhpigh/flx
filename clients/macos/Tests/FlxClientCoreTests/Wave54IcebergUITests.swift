// SPDX-License-Identifier: Apache-2.0

import Foundation
import XCTest
@testable import FlxClientCore

private actor MockWave54Transport: FlxRpcTransport {
    struct RecordedCall: Sendable {
        let method: String
        let params: JSONValue
    }

    private(set) var calls: [RecordedCall] = []
    var effective: [String: JSONValue] = IcebergBuiltinSchema.defaultEffective
    var overrides: [String: IcebergOverrideMeta] = [:]
    var auditEntries: [IcebergAuditEntry] = []
    var requireApprovalForKeys: Set<String> = ["inbound.mixed_port", "safety.kill_switch"]
    var triggerDeadManForKey: String? = "routing.exit_outbound"
    var triggerUndoToastForKey: String? = "routing.mode"

    func setOverrides(_ next: [String: IcebergOverrideMeta]) { overrides = next }
    func setAuditEntries(_ next: [IcebergAuditEntry]) { auditEntries = next }

    private func env(ok: Bool, code: ResponseCode, method: String, facts: JSONValue) -> ResponseEnvelope {
        ResponseEnvelope(
            ok: ok, code: code, stepId: method, retryable: false, facts: facts,
            activeLocale: "en", direction: .ltr, messageKey: ok ? "ok" : "err.approval_required",
            params: [:], message: ok ? "ok" : "confirmation required", nextAction: nil, diagnostic: nil
        )
    }

    func call(method: String, params: JSONValue, locale: String?) async -> ResponseEnvelope {
        calls.append(RecordedCall(method: method, params: params))
        switch method {
        case "config.schema":
            return env(ok: true, code: .ok, method: method, facts: .object([
                "protocol": .string("sovereign.dual-iceberg.v1"),
                "app_id": .string("flx"),
                "config_path": .string("/tmp/apps/flx/config.json"),
                "audit_path": .string("/tmp/apps/flx/audit.jsonl"),
                "total_specs": .int(Int64(IcebergBuiltinSchema.flxSpecs.count))
            ]))
        case "config.get":
            return env(ok: true, code: .ok, method: method, facts: .object([
                "version": .int(2),
                "app_id": .string("flx"),
                "effective": .object(effective),
                "overrides_count": .int(Int64(overrides.count)),
                "pending_deadman": .array([])
            ]))
        case "config.overrides":
            var ovObj: [String: JSONValue] = [:]
            for (k, m) in overrides {
                ovObj[k] = .object([
                    "value": m.value, "updated_by": .string(m.updatedBy),
                    "reason": .string(m.reason), "updated_at_ms": .int(Int64(m.updatedAtMs)), "tx_id": .string(m.txId)
                ])
            }
            return env(ok: true, code: .ok, method: method, facts: .object(["count": .int(Int64(overrides.count)), "overrides": .object(ovObj)]))
        case "config.audit":
            let data = (try? JSONEncoder().encode(auditEntries)) ?? Data("[]".utf8)
            let arr = (try? JSONDecoder().decode(JSONValue.self, from: data)) ?? .array([])
            return env(ok: true, code: .ok, method: method, facts: .object(["count": .int(Int64(auditEntries.count)), "entries": arr]))
        case "config.issue_token":
            let opsHash = params["ops_hash"]?.stringValue ?? "hash"
            let risk = params["risk"]?.stringValue ?? "R2"
            return env(ok: true, code: .ok, method: method, facts: .object([
                "confirm_token": .object([
                    "token": .string("lct-test-token-123"),
                    "ops_hash": .string(opsHash),
                    "risk": .string(risk),
                    "issued_at_ms": .int(1000),
                    "expires_at_ms": .int(61000)
                ])
            ]))
        case "config.set":
            let ops = { () -> [JSONValue] in
                if case .array(let a) = params["ops"] { return a }
                return []
            }()
            let firstKey = ops.first?["key"]?.stringValue ?? "routing.mode"
            let firstVal = ops.first?["value"] ?? .bool(false)
            let hasToken = !(params["confirm_token"]?.stringValue ?? "").isEmpty
            if requireApprovalForKeys.contains(firstKey) && !hasToken {
                let risk = firstKey == "safety.kill_switch" ? "R3" : "R2"
                return env(ok: false, code: .approvalRequired, method: method, facts: .object([
                    "error_code": .string("CONFIRMATION_REQUIRED"),
                    "risk": .string(risk),
                    "ops_hash": .string("sha256-\(firstKey)"),
                    "preview": .object([
                        "app": .string("flx"), "ops_hash": .string("sha256-\(firstKey)"),
                        "highest_risk": .string(risk), "effective_apply_mode": .string("instant"),
                        "requires_confirmation": .bool(true), "deadman_confirm_window_sec": .int(0),
                        "reversible": .bool(true), "highlighted_count": .int(1),
                        "human_summary": .string("Update \(firstKey)"),
                        "items": .array([.object([
                            "key": .string(firstKey), "label_key": .string("flx.cfg.\(firstKey).label"),
                            "kind": .string("config"), "risk_level": .string(risk), "highlighted": .bool(true),
                            "apply_mode": .string("instant"), "confirm_window_sec": .int(0),
                            "before": effective[firstKey] ?? .null, "after": firstVal,
                            "reversible": .bool(true), "summary": .string("Change \(firstKey)")
                        ])])
                    ])
                ]))
            }
            effective[firstKey] = firstVal
            overrides[firstKey] = IcebergOverrideMeta(value: firstVal, updatedBy: "human:macos", reason: "test", updatedAtMs: 1_797_500_000_000, txId: "tx-1")
            var receipt: [String: JSONValue] = [
                "tx_id": .string("tx-\(firstKey)"), "trace_id": .string("tr-1"), "version": .int(3),
                "apply_mode": .string("instant"), "highest_risk": .string("R1"), "latency_ms": .double(0.8),
                "changed_keys": .array([.string(firstKey)]), "summary": .string("Updated \(firstKey)")
            ]
            if triggerDeadManForKey == firstKey {
                receipt["deadman"] = .object([
                    "tx_id": .string("tx-dm-15s"), "deadline_ms": .int(Int64(Date().timeIntervalSince1970 * 1000) + 15_000),
                    "confirm_window_sec": .int(15), "keys": .array([.string(firstKey)]), "summary": .string("Exit node changed")
                ])
            }
            if triggerUndoToastForKey == firstKey {
                receipt["undo_toast"] = .object([
                    "tx_id": .string("tx-undo-5s"), "summary": .string("Routing Mode"),
                    "created_at_ms": .int(1000), "expires_at_ms": .int(6000)
                ])
            }
            return env(ok: true, code: .ok, method: method, facts: .object(["receipt": .object(receipt)]))
        case "config.reset":
            if let k = params["key"]?.stringValue { overrides.removeValue(forKey: k) } else { overrides.removeAll() }
            return env(ok: true, code: .ok, method: method, facts: .object(["reset_count": .int(1)]))
        case "config.confirm":
            return env(ok: true, code: .ok, method: method, facts: .object(["confirmed": .object(["tx_id": params["tx_id"] ?? .string("")])]))
        case "config.undo", "config.rollback":
            return env(ok: true, code: .ok, method: method, facts: .object([
                "receipt": .object([
                    "undo_tx_id": .string("tx-undo-done"), "target_tx_id": params["tx_id"] ?? .string(""),
                    "restored_keys": .array([.string("routing.exit_outbound")]), "version": .int(4),
                    "latency_ms": .double(0.5), "is_time_machine": .bool(method == "config.rollback")
                ])
            ]))
        default:
            return env(ok: true, code: .ok, method: method, facts: .object([:]))
        }
    }
}

final class Wave54IcebergUITests: XCTestCase {
    private func makeDefaults() -> UserDefaults {
        let suite = "dev.flx.tests.wave54.\(UUID().uuidString)"
        let d = UserDefaults(suiteName: suite)!
        d.removePersistentDomain(forName: suite)
        return d
    }

    @MainActor
    func testCommandPaletteBilingualSearchCoversAll20SpecsAndQuickActions() {
        let defaults = makeDefaults()
        let localeStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["zh-Hans"], initialPreference: "zh-Hans")
        let vm = AppViewModel(transport: MockWave54Transport(), localeStore: localeStore, nodeOverrideDefaults: defaults)

        XCTAssertEqual(vm.icebergState.specs.count, 20)
        XCTAssertEqual(vm.icebergState.specs.filter { $0.tier == .L1 }.count, 4)
        XCTAssertEqual(vm.icebergState.specs.filter { $0.tier == .L3 }.count, 16)

        // Empty query returns suggested entries (zero blank empty state)
        let emptyEntries = vm.filteredIcebergPaletteEntries(query: "")
        XCTAssertGreaterThanOrEqual(emptyEntries.count, 3)

        // Bilingual Chinese + English + alias search
        XCTAssertEqual(vm.filteredIcebergPaletteEntries(query: "端口").first?.id, "inbound.mixed_port")
        XCTAssertEqual(vm.filteredIcebergPaletteEntries(query: "kill_switch").first?.id, "safety.kill_switch")
        XCTAssertEqual(vm.filteredIcebergPaletteEntries(query: "分流").first?.id, "routing.mode")
        XCTAssertEqual(vm.filteredIcebergPaletteEntries(query: "操作日志").first?.id, "action.open_audit")
        XCTAssertTrue(vm.filteredIcebergPaletteEntries(query: "dns").contains { $0.id == "dns.fake_ip" })

        // Recording recent IDs pins them to the top (capped at 5)
        vm.recordRecentPaletteId("dns.fake_ip")
        XCTAssertEqual(vm.filteredIcebergPaletteEntries(query: "").first?.id, "dns.fake_ip")
    }

    @MainActor
    func testCustomizedL2HiddenWhenEmptyAndVisibleWhenModified() async {
        let transport = MockWave54Transport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        await vm.refreshIcebergConfig()
        XCTAssertFalse(vm.icebergState.hasCustomizedOverrides, "L2 Customized must be completely hidden when 0 overrides")

        await vm.requestIcebergSet(key: "routing.mode", value: .string("global"))
        XCTAssertTrue(vm.icebergState.hasCustomizedOverrides, "L2 Customized must appear once an override exists")
        XCTAssertEqual(vm.icebergState.overrides["routing.mode"]?.value, .string("global"))

        await vm.requestIcebergReset(key: "routing.mode")
        XCTAssertFalse(vm.icebergState.hasCustomizedOverrides, "L2 Customized must disappear again once reset to 0")
    }

    @MainActor
    func testDeadMan15sCountdownConfirmAndAutoRollbackStateMachine() async {
        let transport = MockWave54Transport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        let dm = IcebergPendingDeadMan(txId: "tx-dm-1", deadlineMs: UInt64(Date().timeIntervalSince1970 * 1000) + 15_000, confirmWindowSec: 15, keys: ["routing.exit_outbound"], summary: "Exit switched")
        vm.activateIcebergDeadMan(dm, startTimer: false)
        XCTAssertEqual(vm.icebergState.deadManRemainingSec, 15)
        XCTAssertFalse(vm.tickDeadManSecond())
        XCTAssertEqual(vm.icebergState.deadManRemainingSec, 14)

        // Confirm keeps change and calls config.confirm
        await vm.confirmIcebergDeadMan()
        XCTAssertNil(vm.icebergState.activeDeadMan)
        let confirmCalls = await transport.calls.filter { $0.method == "config.confirm" }
        XCTAssertEqual(confirmCalls.count, 1)
        XCTAssertEqual(confirmCalls.first?.params["tx_id"], .string("tx-dm-1"))

        // Auto-expiry hits 0 and triggers config.rollback with auto-reverted notice
        vm.activateIcebergDeadMan(dm, startTimer: false)
        vm.icebergState.deadManRemainingSec = 1
        XCTAssertTrue(vm.tickDeadManSecond())
        XCTAssertEqual(vm.icebergState.deadManRemainingSec, 0)
        await vm.rollbackIcebergDeadMan(isAutoTimeout: true)
        XCTAssertNil(vm.icebergState.activeDeadMan)
        XCTAssertNotNil(vm.icebergState.deadManStatusNotice)
        let rollbackCalls = await transport.calls.filter { $0.method == "config.rollback" }
        XCTAssertEqual(rollbackCalls.count, 1)
    }

    @MainActor
    func testUndoToast5sHoverPauseUndoAndAutoDismiss() async {
        let transport = MockWave54Transport()
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        let toast = IcebergUndoToast(txId: "tx-ai-1", summary: "Smart Mode", createdAtMs: 1000, expiresAtMs: 6000)
        vm.activateIcebergUndoToast(toast, startTimer: false)
        XCTAssertEqual(vm.icebergState.undoToastRemainingSec, 5)

        // Hover pauses countdown
        vm.setIcebergUndoToastHovered(true)
        XCTAssertFalse(vm.tickUndoToastSecond())
        XCTAssertEqual(vm.icebergState.undoToastRemainingSec, 5)

        // Unhover resumes countdown to auto-dismiss
        vm.setIcebergUndoToastHovered(false)
        for expected in stride(from: 4, through: 1, by: -1) {
            XCTAssertFalse(vm.tickUndoToastSecond())
            XCTAssertEqual(vm.icebergState.undoToastRemainingSec, expected)
        }
        XCTAssertTrue(vm.tickUndoToastSecond())
        XCTAssertNil(vm.icebergState.activeUndoToast)

        // Active undo calls config.undo
        vm.activateIcebergUndoToast(toast, startTimer: false)
        await vm.undoIcebergToast()
        XCTAssertNil(vm.icebergState.activeUndoToast)
        let undoCalls = await transport.calls.filter { $0.method == "config.undo" }
        XCTAssertEqual(undoCalls.first?.params["tx_id"], .string("tx-ai-1"))
    }

    @MainActor
    func testR2AndR3ConfirmModalIssuesOneShotTokenAndEnforcesR3Guardrail() async {
        let transport = MockWave54Transport()
        let localeStore = GlobalLocaleStore(defaults: makeDefaults(), preferredLanguages: ["en"], initialPreference: "en")
        let vm = AppViewModel(transport: transport, localeStore: localeStore, nodeOverrideDefaults: makeDefaults())

        // R3 Kill Switch requires APPROVAL_REQUIRED -> 3s cooldown + phrase "CONFIRM"
        await vm.requestIcebergSet(key: "safety.kill_switch", value: .bool(false))
        XCTAssertEqual(vm.icebergState.activeConfirmPrompt?.risk, .R3)
        XCTAssertEqual(vm.icebergState.r3CooldownRemaining, 3)
        XCTAssertFalse(vm.canConfirmActiveIcebergModal, "R3 must remain disabled during cooldown and before phrase entry")

        vm.tickR3CooldownSecond(); vm.tickR3CooldownSecond(); vm.tickR3CooldownSecond()
        XCTAssertEqual(vm.icebergState.r3CooldownRemaining, 0)
        XCTAssertFalse(vm.canConfirmActiveIcebergModal, "R3 must still require confirmation phrase")

        vm.icebergState.r3PhraseInput = "CONFIRM"
        XCTAssertTrue(vm.canConfirmActiveIcebergModal)

        await vm.confirmIcebergModal()
        XCTAssertNil(vm.icebergState.activeConfirmPrompt)
        let tokenCalls = await transport.calls.filter { $0.method == "config.issue_token" }
        XCTAssertEqual(tokenCalls.count, 1)
        XCTAssertEqual(tokenCalls.first?.params["risk"], .string("R3"))
        let retrySet = await transport.calls.last { $0.method == "config.set" }
        XCTAssertEqual(retrySet?.params["confirm_token"], .string("lct-test-token-123"))
    }

    @MainActor
    func testConfigAuditAllFilterOmitsActorKindAndDecodesEntries() async {
        let transport = MockWave54Transport()
        let sample = IcebergAuditEntry(
            ts: 1_797_500_000_000, id: "tx-hist-1", app: "flx", actorKind: .ai, actorDetail: "mcp:jvs",
            kind: "config", action: "config.apply", summary: "AI enabled Smart Mode", risk: .R1,
            approval: "auto_r1", before: .string("direct"), after: .string("rule"),
            status: .ok, latencyMs: 1.2, reversible: true, traceId: "tr-1", restoreTo: nil
        )
        await transport.setAuditEntries([sample])
        let vm = AppViewModel(transport: transport, nodeOverrideDefaults: makeDefaults())

        vm.icebergState.auditFilter = .all
        await vm.refreshIcebergAudit()
        let allCall = await transport.calls.last { $0.method == "config.audit" }
        XCTAssertNil(allCall?.params["actor_kind"], "All filter must omit actor_kind so daemon does not restrict to human")
        XCTAssertEqual(vm.icebergState.auditEntries.count, 1)
        XCTAssertEqual(vm.icebergState.auditEntries.first?.actorKind, .ai)

        vm.icebergState.auditFilter = .ai
        await vm.refreshIcebergAudit()
        let aiCall = await transport.calls.last { $0.method == "config.audit" }
        XCTAssertEqual(aiCall?.params["actor_kind"], .string("ai"))
    }

    func testZeroGlobalMonitorLineLimit400AndWave54CopyParity() throws {
        let macosRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let fm = FileManager.default
        let sourcesDir = macosRoot.appendingPathComponent("Sources")
        let enumerator = fm.enumerator(at: sourcesDir, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            guard url.pathExtension == "swift" else { continue }
            let src = try String(contentsOf: url, encoding: .utf8)
            XCTAssertFalse(src.contains("addGlobalMonitorForEvents"), "Forbidden global monitor in \(url.lastPathComponent)")
            XCTAssertFalse(src.contains("CGEventTapCreate"), "Forbidden CGEventTap in \(url.lastPathComponent)")
            let lineCount = src.split(separator: "\n", omittingEmptySubsequences: false).count
            XCTAssertLessThanOrEqual(lineCount, 400, "\(url.lastPathComponent) exceeds 400-line cap (\(lineCount) lines)")
        }

        let locales = ["en", "zh-Hans", "zh-Hant", "ja", "de", "ar"]
        let w54Keys = UiCopyCatalogWave54.allEnglishKeys
        XCTAssertGreaterThanOrEqual(w54Keys.count, 100)
        for loc in locales {
            for key in w54Keys {
                XCTAssertTrue(UiCopyCatalog.hasDirectTranslation(key: key, locale: loc), "Missing \(loc)[\(key)]")
                let text = UiCopyCatalog.translate(key: key, chain: [loc])
                XCTAssertFalse(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                for scalar in text.unicodeScalars {
                    let cp = scalar.value
                    XCTAssertFalse((0x1F300...0x1FAFF).contains(cp) || (0x2600...0x27BF).contains(cp), "Forbidden emoji/dingbat in \(loc)[\(key)]")
                }
            }
        }
    }

    @MainActor
    func testWave56SchemaAlignmentAndFreshEffectiveAfterConfigSet() async {
        let langSpec = IcebergBuiltinSchema.flxSpecs.first { $0.key == "general.language" }
        XCTAssertEqual(langSpec?.enumValues, ["system", "zh-CN", "zh-TW", "en", "ja", "ko"])

        let transport = MockWave54Transport()
        let defaults = makeDefaults()
        let themeCtrl = ThemeController(defaults: defaults, systemAppearance: .light, initialPreference: .system)
        let localeStore = GlobalLocaleStore(defaults: defaults, preferredLanguages: ["en-US"], initialPreference: "system")
        let vm = AppViewModel(transport: transport, themeController: themeCtrl, localeStore: localeStore, nodeOverrideDefaults: defaults)

        // requestIcebergSet must apply fresh effective AFTER refreshIcebergConfig()
        await vm.requestIcebergSet(key: "general.theme", value: .string("dark"))
        XCTAssertEqual(vm.themeController.preference, .dark)
        await vm.requestIcebergSet(key: "general.language", value: .string("zh-CN"))
        XCTAssertEqual(vm.localeStore.preference, "zh-Hans")

        // Online setThemePreference / setLocalePreference route through config.set
        await vm.setThemePreference(.light)
        await vm.setLocalePreference("zh-Hant")
        let setCalls = await transport.calls.filter { $0.method == "config.set" }
        let opsValues = setCalls.compactMap { call -> (String, String)? in
            guard case .array(let ops) = call.params["ops"],
                  let k = ops.first?["key"]?.stringValue,
                  let v = ops.first?["value"]?.stringValue else { return nil }
            return (k, v)
        }
        XCTAssertTrue(opsValues.contains { $0.0 == "general.theme" && $0.1 == "light" })
        XCTAssertTrue(opsValues.contains { $0.0 == "general.language" && $0.1 == "zh-TW" })
    }
}
