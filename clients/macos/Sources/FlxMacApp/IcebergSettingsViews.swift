// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Compact `@MainActor` Strategy B pure-monochrome UI builders for `sovereign.dual-iceberg.v1`:
/// - Quiet `⌘K` Settings footer
/// - Advanced reset/open rows + standalone Activity Log & Time Machine
/// - R2/R3 merged confirmation modal, 15s Dead-Man's Switch banner, 5s AI Undo Toast
@MainActor
enum IcebergSettingsUI {
    // MARK: - Centered Right-Stage Bottom `⌘K` Hint (`settings-foot-hint` in `flx-design.html` L15800)

    @inline(never)
    static func cmdKFooter(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let p = palette
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let kbdBadge = _flxHoverState { hov in
            _flxPlainBtn(
                flxH2(2.5,
                    flxActionIcon(.cmdKey, size: 11, color: p.textPrimary),
                    p.t("K", _fs(22, 1, 21))
                )
                .flxPadH(6).flxFrame(height: 20)
                .craftBoxSurface(fill: hov ? p.btnHover : p.cardSurface, border: p.borderStrong, radius: 5, lineWidth: 0.5)
                .flxShapeRR(5)
            ) { viewModel.openCommandPalette() }
        }
        let hintLabel = viewModel.releaseScope == .v1
            ? L("快速搜索设置项")
            : localeStore.ui(_Uk.iceberg_nav_cmdk_hint, "shortcut", "\u{2066}⌘K\u{2069}")
        return flxH3(5,
            p.t(L("没找到想要的？按"), _fs(23, 0, 22)),
            kbdBadge,
            p.t(hintLabel, _fs(23, 0, 22))
        )
        .flxFlexFrame(maxWidth: .infinity, alignment: .center)
        .flxPad(EdgeInsets(top: 10, leading: 28, bottom: 12, trailing: 28))
        .flxFillBg(p.stage)
    }

    @inline(never)
    static func revealConfigFile(viewModel: AppViewModel, localeStore: GlobalLocaleStore) {
        if let target = Wave54ConfigState.resolveConfigRevealTarget(path: viewModel.icebergState.configPath) {
            if target.isFile { NSWorkspace.shared.selectFile(target.path, inFileViewerRootedAtPath: "") }
            else { NSWorkspace.shared.open(URL(fileURLWithPath: target.path, isDirectory: true)) }
        } else {
            viewModel.showToast(localeStore.ui(_Uk.iceberg_adv_open_config_failed), tone: .error, page: .settings, logToRuntime: false)
        }
    }

    @inline(never)
    static func copyCliCommands(viewModel: AppViewModel) {
        let st = viewModel.icebergState
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString("flxctl config get\nflxctl config overrides\nflxctl config audit --limit 20", forType: .string)
        st.cliCopiedNotice = true; st.notifyChange()
        flxTask { try? await Task.sleep(nanoseconds: 1_800_000_000); st.cliCopiedNotice = false; st.notifyChange() }
    }

    // MARK: - Advanced Dual-Iceberg Actions & Activity Log Time Machine

    @inline(never)
    static func advancedIcebergRows(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> [AnyView] {
        let p = palette
        let st = viewModel.icebergState
        return [
            advActionRow(
                icon: "doc.text",
                title: localeStore.ui("iceberg.adv.config_file_label"),
                trailing: p.ub(localeStore, "iceberg.adv.reveal_in_finder") { revealConfigFile(viewModel: viewModel, localeStore: localeStore) },
                p: p
            ),
            advActionRow(
                icon: "arrow.counterclockwise",
                title: localeStore.ui("iceberg.adv.reset_defaults_label"),
                trailing: p.ubt(localeStore, _Uk.iceberg_l2_reset_all, nil, _bf(28, 12, 24, true, !st.hasCustomizedOverrides)) { await viewModel.requestIcebergResetAll() },
                p: p
            )
        ]
    }

    @inline(never)
    private static func advActionRow(icon: String, title: String, trailing: AnyView, p: FlxCraftPalette) -> AnyView {
        flxH3(12, flxH2(8, p.ic(icon, _fs(27, 0, 22)).flxFrame(width: 18), p.t(title, _fs(26, 1, 21))), flxSpacer(12), trailing).flxPadH(16).flxFrame(height: 50)
    }

    @inline(never)
    static func auditLogPanel(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let p = palette
        let st = viewModel.icebergState
        let filters = IcebergAuditFilterKind.allCases
        let searchBind = Binding<String>(
            get: { viewModel.icebergState.auditSearchQuery },
            set: { next in
                viewModel.icebergState.auditSearchQuery = next; viewModel.icebergState.notifyChange()
                flxTask { await viewModel.refreshIcebergAudit() }
            }
        )
        let searchPlaceholder = viewModel.releaseScope == .v1 ? V1Copy.t(localeStore, "搜索操作记录…") : localeStore.ui(_Uk.iceberg_log_search_placeholder)
        let filterSeg = flxSegmented(labels: filters.map { localeStore.ui($0.labelKey) }, selected: filters.firstIndex(of: st.auditFilter) ?? 0, palette: p, compact: true) { idx in
            st.auditFilter = filters[idx]; st.notifyChange()
            flxTask { await viewModel.refreshIcebergAudit() }
        }
        let searchField = flxH2(6,
            p.ic("magnifyingglass", _fs(21, 0, 23)),
            flxTextField(searchPlaceholder, text: searchBind, size: 11.5, color: p.textPrimary)
        ).flxPadH(9).flxFrame(height: 28).flxBox(p, 9, 5, 7)
        let adaptiveFilterRow = flxFitH(
            flxH3(8, filterSeg.flxNoWrap(), flxSpacer(8), searchField.flxFlexFrame(minWidth: 140, maxWidth: 220)),
            flxV2(8, flxScroll(.horizontal, indicators: false, filterSeg), searchField.flxFlexFrame(maxWidth: .infinity))
        )
        let topBar = flxV2(10,
            flxSp2(8,
                p.u(localeStore, _Uk.iceberg_log_subtitle, _fs(23, 0, 22, 2)),
                p.b(localeStore.ui(st.exportAuditNotice != nil ? "iceberg.log.exported" : "iceberg.log.export")) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(viewModel.exportSanitizedIcebergAuditText(), forType: .string)
                    viewModel.showToast(V1Copy.t(localeStore, "已复制操作日志"), tone: .info, logToRuntime: false)
                    st.exportAuditNotice = "ok"; st.notifyChange()
                    flxTask { try? await Task.sleep(nanoseconds: 1_800_000_000); st.exportAuditNotice = nil; st.notifyChange() }
                }
            ),
            adaptiveFilterRow
        )

        let listContainer: AnyView
        if st.auditEntries.isEmpty {
            listContainer = flxVC2(6,
                p.ic("clock.arrow.circlepath", _fs(34, 0, 23)),
                p.u(localeStore, _Uk.iceberg_log_empty, _fs(24, 0, 23))
            )
            .flxFlexFrame(maxWidth: .infinity, minHeight: 280)
            .craftElevatedCard(palette: p, cornerRadius: 10)
        } else {
            var rows: [AnyView] = []
            let slice = Array(st.auditEntries.prefix(30))
            for idx in slice.indices {
                if idx > 0 { rows.append(p.div()) }
                rows.append(auditEntryRow(entry: slice[idx], vm: viewModel, loc: localeStore, p: p))
            }
            listContainer = flxScroll(.vertical, indicators: true, flxVL(0, rows))
                .flxFlexFrame(maxWidth: .infinity, minHeight: 240, maxHeight: 372)
                .craftElevatedCard(palette: p, cornerRadius: 10)
        }
        return flxV2(12, topBar, listContainer).flxPad(.bottom, 18)
    }

    /// Strips raw daemon risk codes (`R0`/`R2`), `ops_hash=...`, and internal English error strings
    /// into clean, jargon-free human summaries; full raw details remain inside the expandable drawer.
    private static func humanizeAuditSummary(_ raw: String, loc: GlobalLocaleStore) -> String {
        let low = raw.lowercased()
        let L: (String) -> String = { V1Copy.t(loc, $0) }
        if low.contains("human local confirmation required") || low.contains("拒绝配置变更") {
            return L("高危变更已拦截 · 需本机确认")
        }
        if low.contains("instant theme") || low.contains("prefs.theme") || low.contains("general.theme") {
            return L("更新外观主题偏好")
        }
        if low.contains("instant locale") || low.contains("instant language") || low.contains("prefs.locale") || low.contains("general.language") || low.contains("language") {
            return L("更新界面语言偏好")
        }
        if low.contains("inbound.mixed_port") || low.contains("mixed port") {
            return L("修改本机代理端口")
        }
        if low.contains("inbound.allow_lan") || low.contains("allow lan") {
            return L("修改局域网共享代理")
        }
        if low.contains("safety.kill_switch") || low.contains("kill switch") {
            return L("修改断网保护开关")
        }
        if low.contains("rollback") || low.contains("回滚") || low.contains("restore") {
            return L("恢复配置到历史快照")
        }
        if low.contains("reset") || low.contains("重置") {
            return L("重置偏好设置")
        }
        if (raw.hasPrefix("共 ") || raw.hasPrefix("共")) && raw.contains("项变更") {
            return L("已应用配置变更")
        }
        if let hashRange = raw.range(of: " (ops_hash=") {
            return String(raw[..<hashRange.lowerBound]).trimmingCharacters(in: .whitespacesAndNewlines)
        }
        return raw
    }

    private static func humanizeAuditSource(_ entry: IcebergAuditEntry, loc: GlobalLocaleStore) -> String {
        let L: (String) -> String = { V1Copy.t(loc, $0) }
        let det = entry.actorDetail.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if det == "macos" || det == "desktop" || det == "app" { return L("macOS 客户端") }
        if det == "cli" || det == "flxctl" { return L("终端命令行") }
        if det == "mcp" { return L("外部 AI (MCP)") }
        if !entry.actorDetail.isEmpty { return entry.actorDetail }
        switch entry.actorKind {
        case .ai: return L("外部 AI (MCP)")
        case .system: return L("系统守护")
        case .human: return L("本机操作")
        }
    }

    @inline(never)
    private static func auditEntryRow(entry: IcebergAuditEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.icebergState
        let expanded = st.expandedAuditEntryId == entry.id
        let isAlert = entry.status == .failed || entry.status == .rolledBack || entry.risk >= .R2
        let iconName: String = isAlert
            ? "exclamationmark.triangle"
            : (entry.actorKind == .ai ? "terminal" : (entry.actorKind == .system ? "gearshape" : "person"))
        let iconColor: Color = entry.status == .failed ? p.statusRed : (isAlert ? p.statusAmber : p.textSecondary)
        let sourceLabel = humanizeAuditSource(entry, loc: loc)
        let cleanTitle = humanizeAuditSummary(entry.summary, loc: loc)

        let tsDate = Date(timeIntervalSince1970: TimeInterval(entry.ts) / 1000.0)
        let f = DateFormatter(); f.dateFormat = "HH:mm:ss"
        let metaLine = "\(f.string(from: tsDate)) · \(sourceLabel)"
        var topRow: [AnyView] = [
            flxIcon(iconName, 12.5, .medium, iconColor).flxFrame(width: 26, height: 26).flxBox(p, 4, 5, 7),
            flxV2(2,
                p.t(cleanTitle, _fs(24, 1, 21, 1)),
                flxH2(6,
                    p.m(metaLine, _fs(21, 0, 23, 1)),
                    entry.status == .failed ? p.dot(30, 5) : (isAlert ? p.dot(29, 5) : AnyView(EmptyView()))
                )
            ),
            flxSpacer(4)
        ]
        if entry.status == .rolledBack {
            topRow.append(p.u(loc, _Uk.iceberg_log_reverted, _fs(21, 0, 23)).flxPadH(7).flxFrame(height: 20).flxBox(p, 17, 18, 5))
        } else if entry.reversible {
            topRow.append(p.ubt(loc, _Uk.iceberg_toast_undo, nil, _bf(22, 8, 24, false, false)) { await vm.undoIcebergAuditEntry(entry) })
        }
        topRow.append(_flxPlainBtn(p.ic(expanded ? "chevron.up" : "chevron.down", _fs(19, 1, 23)).flxFrame(width: 22, height: 22)) {
            st.expandedAuditEntryId = expanded ? nil : entry.id; st.notifyChange()
        })
        var content: [AnyView] = [flxHL(10, topRow)]
        if expanded {
            content.append(p.div())
            var detailLines: [AnyView] = [
                p.t("\(loc.ui(_Uk.iceberg_log_before)): \(vm.formatIcebergValue(entry.before))", _fs(22, 0, 22, 1)),
                p.t("\(loc.ui(_Uk.iceberg_log_after)): \(vm.formatIcebergValue(entry.after))", _fs(22, 0, 21, 1))
            ]
            if cleanTitle != entry.summary {
                detailLines.append(p.t(entry.summary, _fs(20, 0, 23, 2)))
            }
            content.append(flxSp2(8, flxVL(3, detailLines), p.ubt(loc, _Uk.iceberg_log_restore_here, nil, _bf(24, 9, 24, false, false)) { await vm.restoreIcebergAuditTo(entry) }))
        }
        return flxVL(6, content).flxPad(14, 11)
    }

    // MARK: - R2 / R3 Merged Confirmation Modal, 15s Dead-Man Banner, 5s AI Undo Toast

    @inline(never)
    static func confirmModalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.icebergState
        guard let prompt = st.activeConfirmPrompt else { return AnyView(EmptyView()) }
        let p = palette
        let items = prompt.preview?.items ?? []
        let count = max(1, items.count)
        let isR3 = prompt.risk == .R3
        var parts: [AnyView] = [
            flxSp2(8, p.t(localeStore.ui(_Uk.iceberg_confirm_title, "count", "\(count)"), _fs(30, 2, 21)).flxTrack(-0.2), p.u(localeStore, prompt.isAiInitiated ? "iceberg.confirm.by_ai" : "iceberg.confirm.by_human", _fs(21, 1, 22))
                    .flxPill(p, 20, 8, 17, 18, 6))
        ]
        if !items.isEmpty {
            var diffRows: [AnyView] = []
            for item in items {
                let dotColor = item.riskLevel == .R3 ? p.statusRed : (item.riskLevel == .R2 ? p.statusAmber : p.textTertiary)
                let label = localeStore.ui(item.labelKey)
                let beforeStr = viewModel.formatIcebergValue(item.before)
                let afterStr = viewModel.formatIcebergValue(item.after)
                let riskNote = localeStore.ui(item.riskLevel == .R3 ? "iceberg.confirm.risk_critical" : "iceberg.confirm.risk_high")
                diffRows.append(flxHList(alignment: .top, spacing: 8, [
                    CraftStatusDot(color: dotColor).flxPad(.top, 5),
                    flxV2(2, p.t("\(label): \(beforeStr) → \(afterStr)", _fs(25, 1, 21)), p.t(riskNote, _fs(22, 0, 22))),
                    flxSpacer()
                ]))
            }
            parts.append(flxVC(8, diffRows).flxPad(12).flxBox(p, 4, 6, 10))
        } else {
            parts.append(p.t(prompt.reasonText, _fs(25, 0, 22, 2)))
        }
        if (prompt.preview?.deadmanConfirmWindowSec ?? 0) > 0 {
            parts.append(flxH2(6, p.dot(29), p.u(localeStore, _Uk.iceberg_confirm_deadman_note, _fs(23, 0, 29, 2))))
        }
        if isR3 {
            let word = localeStore.ui(_Uk.iceberg_confirm_r3_word)
            let phraseBind = Binding<String>(get: { st.r3PhraseInput }, set: { st.r3PhraseInput = $0; st.notifyChange() })
            parts.append(flxV2(6, p.t(localeStore.ui(_Uk.iceberg_confirm_r3_prompt, "word", word), _fs(23, 1, 30)), flxTextField(word, text: phraseBind, size: 12.5, weight: .medium, color: p.textPrimary)
                    .flxPadH(10).flxFrame(height: 30)
                    .flxBox(p, 9, 5, 7)))
        }
        let applyLabel = (isR3 && st.r3CooldownRemaining > 0)
            ? localeStore.ui(_Uk.iceberg_confirm_r3_cooldown, "sec", "\(st.r3CooldownRemaining)")
            : localeStore.ui(_Uk.iceberg_confirm_apply)
        parts.append(flxH3(8, flxSpacer(), p.ub(localeStore, _Uk.iceberg_confirm_cancel, nil, _bf(30, 14, 24, false, false)) {
                viewModel.cancelIcebergModal()
            }, p.pbt(applyLabel, nil, _bf(30, 14, 24, false, !viewModel.canConfirmActiveIcebergModal)) { await viewModel.confirmIcebergModal() }))
        return flxZList(alignment: .center, [
            AnyView(Color.black.opacity(p.isDark ? 0.45 : 0.16)).flxFill(),
            flxVL(14, parts).flxPad(20).flxFrame(width: 456).craftElevatedCard(palette: p, cornerRadius: 16)
        ])
    }

    @inline(never)
    static func deadManBannerOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.icebergState
        let p = palette
        if st.activeDeadMan != nil {
            return flxH5(12, p.dot(29, 8), flxV2(2, p.u(localeStore, _Uk.iceberg_rollback_title, _fs(25, 2, 21)), p.m(localeStore.ui(_Uk.iceberg_rollback_countdown, "sec", "\(st.deadManRemainingSec)"), _fs(23, 0, 22))), flxSpacer(), p.ubt(localeStore, _Uk.iceberg_rollback_revert, nil, _bf(28, 10, 24, false, false)) { await viewModel.rollbackIcebergDeadMan(isAutoTimeout: false) }, p.upbt(localeStore, _Uk.iceberg_rollback_keep, nil, _bf(28, 12, 24, false, false)) { await viewModel.confirmIcebergDeadMan() })
            .flxPad(16, 11).flxFrame(width: 480)
            .craftBoxSurface(fill: p.isDark ? Color(hex: 0x212121) : Color.white, border: p.statusAmber.opacity(0.45), radius: 12, lineWidth: 0.5)
            .flxShadow(color: Color.black.opacity(p.isDark ? 0.35 : 0.10), radius: 12, y: 4)
            .flxPad(.top, 14)
        }
        if let notice = st.deadManStatusNotice, !notice.isEmpty {
            return flxH3(8, p.dot(22), p.t(notice, _fs(24, 1, 21)), _flxPlainBtn(p.ic("xmark", _fs(20, 1, 22)).flxFrame(width: 20, height: 20)) {
                    st.deadManStatusNotice = nil; st.notifyChange()
                }).flxPad(14, 9).craftElevatedCard(palette: p, cornerRadius: 10).flxPad(.top, 14)
        }
        return AnyView(EmptyView())
    }

    @inline(never)
    static func undoToastOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.icebergState
        guard let toast = st.activeUndoToast else { return AnyView(EmptyView()) }
        let p = palette
        return flxH5(10, p.ic("sparkles", _fs(24, 1, 22)), p.t(localeStore.ui(_Uk.iceberg_toast_ai_done, "summary", toast.summary), _fs(24, 1, 21, 1)), flxSpacer(), p.ubt(localeStore, _Uk.iceberg_toast_undo, nil, _bf(24, 9, 24, false, false)) { await viewModel.undoIcebergToast() }, _flxPlainBtn(p.ic("xmark", _fs(20, 1, 22)).flxFrame(width: 20, height: 20)) {
                viewModel.dismissIcebergUndoToast()
            })
        .flxPad(12, 9).flxFrame(width: 336, height: 44)
        .craftBoxSurface(fill: p.isDark ? Color(hex: 0x242424) : Color.white, border: p.cardBorder, radius: 12, lineWidth: 0.5)
        .flxShadow(color: Color.black.opacity(p.isDark ? 0.35 : 0.10), radius: 10, y: 4)
        .flxHover { viewModel.setIcebergUndoToastHovered($0) }
        .flxPad(.trailing, 20).flxPad(.bottom, 20)
    }
}
