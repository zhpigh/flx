// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Compact `@MainActor` Strategy B pure-monochrome UI builders for Wave 54B `sovereign.dual-iceberg.v1`:
/// - L2 `已自定义` cards (hidden when 0 overrides)
/// - Quiet `⌘K` Settings footer
/// - Advanced rows + embedded Activity Log & Time Machine
/// - R2/R3 merged confirmation modal, 15s Dead-Man's Switch banner, 5s AI Undo Toast
@MainActor
enum IcebergSettingsUI {
    // MARK: - L2 Customized Section (Hidden when 0 overrides)

    @inline(never)
    static func customizedSection(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView? {
        let st = viewModel.icebergState
        guard st.hasCustomizedOverrides else { return nil }
        let p = palette
        let sortedKeys = st.overrides.keys.sorted()
        var cards: [AnyView] = []
        for key in sortedKeys {
            guard let meta = st.overrides[key] else { continue }
            let spec = st.specs.first(where: { $0.key == key })
            cards.append(overrideCard(key: key, meta: meta, spec: spec, vm: viewModel, loc: localeStore, p: p))
        }
        return flxVList(alignment: .leading, spacing: 10, [
            flxHList(alignment: .center, spacing: 8, [
                flxVList(alignment: .leading, spacing: 2, [
                    flxHList(spacing: 6, [
                        flxText(localeStore.ui("iceberg.nav.customized"), 11.5, .medium, p.textSecondary),
                        flxText("\(sortedKeys.count)", 10.5, .semibold, p.textSecondary, .monospaced)
                            .flxPad(.horizontal, 6).flxFrame(height: 18)
                            .craftCapsuleSurface(fill: p.badgeFill, border: p.badgeBorder, lineWidth: 0.5)
                    ]),
                    flxText(localeStore.ui("iceberg.l2.subtitle"), 11, .regular, p.textTertiary)
                ]).flxPad(.leading, 4),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("iceberg.l2.reset_all"), height: 26, horizontalPadding: 10, palette: p, disabled: st.isMutatingConfig) {
                    flxTask { await viewModel.requestIcebergResetAll() }
                }
            ]),
            flxVList(spacing: 10, cards)
        ])
    }

    @inline(never)
    private static func overrideCard(key: String, meta: IcebergOverrideMeta, spec: IcebergCapabilitySpec?, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let label = spec.map { loc.ui($0.labelKey) } ?? key
        let actorKey = meta.actorKind == .ai ? "iceberg.actor.by_ai" : (meta.actorKind == .system ? "iceberg.actor.by_system" : "iceberg.actor.by_human")
        let curText = vm.formatIcebergValue(meta.value, spec: spec)
        let defText = vm.formatIcebergValue(spec?.defaultValue ?? .null, spec: spec)
        var lines: [AnyView] = [
            flxHList(alignment: .center, spacing: 8, [
                flxText(label, 13.5, .medium, p.textPrimary).flxLineLimit(1),
                flxText(loc.ui(actorKey), 10.5, .medium, p.textSecondary)
                    .flxPad(.horizontal, 7).flxFrame(height: 20)
                    .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 6, lineWidth: 0.5),
                flxSpacer(),
                CraftBorderedButton(title: loc.ui("iceberg.l2.adjust"), height: 24, horizontalPadding: 9, palette: p) {
                    vm.openCommandPalette()
                    vm.icebergState.paletteExpandedKey = key
                    vm.icebergState.paletteEditBuffer = meta.value.stringValue ?? (meta.value.uint64Value.map(String.init) ?? "")
                    vm.icebergState.notifyChange()
                },
                CraftBorderedButton(title: loc.ui("iceberg.l2.reset_one"), height: 24, horizontalPadding: 9, palette: p) {
                    flxTask { await vm.requestIcebergReset(key: key) }
                }
            ]),
            flxText(loc.ui("iceberg.l2.current_vs_default", params: ["current": curText, "default": defText]), 12, .regular, p.textSecondary)
        ]
        let reason = meta.reason.trimmingCharacters(in: .whitespacesAndNewlines)
        if !reason.isEmpty {
            lines.append(flxText(loc.ui("iceberg.l2.reason", params: ["reason": reason]), 11.5, .regular, p.textTertiary).flxLineLimit(1))
        }
        return flxVList(alignment: .leading, spacing: 6, lines).flxPad(flxEdge(16, 13)).craftElevatedCard(palette: p, cornerRadius: 12)
    }

    // MARK: - Quiet Bottom `⌘K` Sidebar Entry

    @inline(never)
    static func cmdKFooter(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let p = palette
        return _flxPlainBtn(
            flxHList(alignment: .center, spacing: 6, [
                flxText(localeStore.ui("iceberg.nav.cmdk_hint", params: ["shortcut": "⌘K"]), 10.5, .regular, p.textSecondary)
                    .flxTrack(-0.15)
                    .flxLineLimit(2)
                    .flxFixed(horizontal: false, vertical: true)
                    .flxFlexFrame(maxWidth: .infinity, alignment: .leading),
                flxText("⌘K", 10, .medium, p.textSecondary, .monospaced)
                    .flxPad(.horizontal, 5).flxFrame(height: 19)
                    .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
            ]).flxPad(flxEdge(6, 8)).flxShapeRR(8)
        ) { viewModel.openCommandPalette() }
    }

    @inline(never)
    static func revealConfigFile(viewModel: AppViewModel, localeStore: GlobalLocaleStore) {
        if let target = Wave54ConfigState.resolveConfigRevealTarget(path: viewModel.icebergState.configPath) {
            if target.isFile { NSWorkspace.shared.selectFile(target.path, inFileViewerRootedAtPath: "") }
            else { NSWorkspace.shared.open(URL(fileURLWithPath: target.path, isDirectory: true)) }
        } else {
            viewModel.showToast(localeStore.ui("iceberg.adv.open_config_failed"), tone: .error, page: .settings, logToRuntime: false)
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
        var rows: [AnyView] = [
            flxDivider(p.hairline),
            advActionRow(icon: "doc.text", title: localeStore.ui("iceberg.adv.open_config"), trailing: CraftBorderedButton(
                title: localeStore.ui("iceberg.adv.open_config"), height: 26, horizontalPadding: 10, palette: p
            ) { revealConfigFile(viewModel: viewModel, localeStore: localeStore) }, p: p),
            flxDivider(p.hairline),
            advActionRow(icon: "terminal", title: localeStore.ui("iceberg.adv.copy_cli"), trailing: CraftBorderedButton(
                title: localeStore.ui(st.cliCopiedNotice ? "iceberg.adv.copied" : "iceberg.adv.copy_cli"), height: 26, horizontalPadding: 10, palette: p
            ) { copyCliCommands(viewModel: viewModel) }, p: p),
            flxDivider(p.hairline),
            advActionRow(icon: "clock.arrow.circlepath", title: localeStore.ui("iceberg.adv.audit_log"), trailing: CraftBorderedButton(
                title: localeStore.ui(st.isAuditPanelExpanded ? "iceberg.val.back" : "iceberg.adv.audit_log"), height: 26, horizontalPadding: 10, palette: p
            ) {
                st.isAuditPanelExpanded.toggle(); st.notifyChange()
                if st.isAuditPanelExpanded { flxTask { await viewModel.refreshIcebergAudit() } }
            }, p: p)
        ]
        if st.isAuditPanelExpanded {
            rows.append(auditLogPanel(viewModel: viewModel, localeStore: localeStore, palette: p))
        }
        if st.hasCustomizedOverrides {
            rows.append(flxDivider(p.hairline))
            rows.append(advActionRow(icon: "arrow.counterclockwise", title: localeStore.ui("iceberg.l2.reset_all"), trailing: CraftBorderedButton(
                title: localeStore.ui("iceberg.l2.reset_all"), destructive: true, height: 26, horizontalPadding: 10, palette: p
            ) { flxTask { await viewModel.requestIcebergResetAll() } }, p: p))
        }
        return rows
    }

    @inline(never)
    private static func advActionRow(icon: String, title: String, trailing: AnyView, p: FlxCraftPalette) -> AnyView {
        flxHList(spacing: 8, [
            flxIcon(icon, 12.5, .regular, p.textSecondary).flxFrame(width: 16),
            flxText(title, 12.5, .medium, p.textPrimary),
            flxSpacer(),
            trailing
        ]).flxFrame(height: 44)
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
        var items: [AnyView] = [
            flxHList(spacing: 8, [
                flxText(localeStore.ui("iceberg.log.subtitle"), 11, .regular, p.textTertiary).flxFixed(horizontal: false, vertical: true),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui(st.exportAuditNotice != nil ? "iceberg.log.exported" : "iceberg.log.export"), height: 24, horizontalPadding: 9, palette: p) {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(viewModel.exportSanitizedIcebergAuditText(), forType: .string)
                    st.exportAuditNotice = "ok"; st.notifyChange()
                    flxTask { try? await Task.sleep(nanoseconds: 1_800_000_000); st.exportAuditNotice = nil; st.notifyChange() }
                }
            ]),
            flxHList(spacing: 8, [
                flxSegmented(labels: filters.map { localeStore.ui($0.labelKey) }, selected: filters.firstIndex(of: st.auditFilter) ?? 0, palette: p, compact: true) { idx in
                    st.auditFilter = filters[idx]; st.notifyChange()
                    flxTask { await viewModel.refreshIcebergAudit() }
                },
                flxSpacer(),
                AnyView(TextField(localeStore.ui("iceberg.log.search_placeholder"), text: searchBind)
                    .font(flxFont(11.5, .regular)).foregroundColor(p.textPrimary))
                    .flxPlainTextField().flxPad(.horizontal, 8).flxFrame(width: 170, height: 26)
                    .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 6, lineWidth: 0.5)
            ])
        ]
        if st.auditEntries.isEmpty {
            items.append(flxText(localeStore.ui("iceberg.log.empty"), 12, .regular, p.textTertiary).flxPad(.vertical, 10))
        } else {
            var rows: [AnyView] = []
            for entry in st.auditEntries.prefix(20) {
                rows.append(auditEntryRow(entry: entry, vm: viewModel, loc: localeStore, p: p))
            }
            items.append(flxVList(spacing: 6, rows))
        }
        return flxVList(alignment: .leading, spacing: 10, items)
            .flxPad(12).craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 10, lineWidth: 0.5)
            .flxPad(.vertical, 8)
    }

    @inline(never)
    private static func auditEntryRow(entry: IcebergAuditEntry, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.icebergState
        let expanded = st.expandedAuditEntryId == entry.id
        let badgeKey = entry.actorKind == .ai ? "iceberg.actor.ai" : (entry.actorKind == .system ? "iceberg.actor.system" : "iceberg.actor.human")
        let badge: AnyView = entry.actorKind == .ai
            ? flxHList(spacing: 3, [flxIcon("sparkles", 9.5, .medium, p.textSecondary), flxText(loc.ui(badgeKey), 10.5, .medium, p.textPrimary)])
                .flxFrame(width: 46, height: 20).craftBoxSurface(fill: p.rowSelectedFill, border: p.hairline, radius: 5, lineWidth: 0.5)
            : flxText(loc.ui(badgeKey), 10.5, .medium, entry.actorKind == .system ? p.textTertiary : p.textPrimary)
                .flxFrame(width: 46, height: 20)
                .craftBoxSurface(fill: .clear, border: entry.actorKind == .human ? p.cardBorder : .clear, radius: 5, lineWidth: 0.5)

        let tsDate = Date(timeIntervalSince1970: TimeInterval(entry.ts) / 1000.0)
        let f = DateFormatter(); f.dateFormat = "HH:mm:ss"
        var topRow: [AnyView] = [
            badge,
            flxVList(alignment: .leading, spacing: 2, [
                flxText(entry.summary, 12, .medium, p.textPrimary).flxLineLimit(1),
                flxHList(spacing: 6, [
                    flxText(f.string(from: tsDate), 10.5, .regular, p.textTertiary, .monospaced),
                    entry.status == .failed ? CraftStatusDot(color: p.statusRed, size: 5) : (entry.risk >= .R2 ? CraftStatusDot(color: p.statusAmber, size: 5) : AnyView(EmptyView()))
                ])
            ]),
            flxSpacer()
        ]
        if entry.status == .rolledBack {
            topRow.append(flxText(loc.ui("iceberg.log.reverted"), 11, .regular, p.textTertiary))
        } else if entry.reversible {
            topRow.append(CraftBorderedButton(title: loc.ui("iceberg.toast.undo"), height: 22, horizontalPadding: 8, palette: p) {
                flxTask { await vm.undoIcebergAuditEntry(entry) }
            })
        }
        topRow.append(_flxPlainBtn(flxIcon(expanded ? "chevron.up" : "chevron.down", 10, .medium, p.textTertiary).flxFrame(width: 22, height: 22)) {
            st.expandedAuditEntryId = expanded ? nil : entry.id; st.notifyChange()
        })
        var content: [AnyView] = [flxHList(spacing: 8, topRow)]
        if expanded {
            content.append(flxDivider(p.hairline))
            content.append(flxHList(spacing: 8, [
                flxVList(alignment: .leading, spacing: 3, [
                    flxText("\(loc.ui("iceberg.log.before")): \(vm.formatIcebergValue(entry.before))", 11, .regular, p.textSecondary).flxLineLimit(1),
                    flxText("\(loc.ui("iceberg.log.after")): \(vm.formatIcebergValue(entry.after))", 11, .regular, p.textPrimary).flxLineLimit(1)
                ]),
                flxSpacer(),
                CraftBorderedButton(title: loc.ui("iceberg.log.restore_here"), height: 24, horizontalPadding: 9, palette: p) {
                    flxTask { await vm.restoreIcebergAuditTo(entry) }
                }
            ]))
        }
        return flxVList(alignment: .leading, spacing: 6, content).flxPad(flxEdge(10, 8))
            .craftBoxSurface(fill: p.cardSurface, border: p.hairline, radius: 8, lineWidth: 0.5)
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
            flxHList(spacing: 8, [
                flxText(localeStore.ui("iceberg.confirm.title", params: ["count": "\(count)"]), 15, .semibold, p.textPrimary).flxTrack(-0.2),
                flxSpacer(),
                flxText(localeStore.ui(prompt.isAiInitiated ? "iceberg.confirm.by_ai" : "iceberg.confirm.by_human"), 10.5, .medium, p.textSecondary)
                    .flxPad(.horizontal, 8).flxFrame(height: 20).craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 6, lineWidth: 0.5)
            ])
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
                    CraftStatusDot(color: dotColor, size: 6).flxPad(.top, 5),
                    flxVList(alignment: .leading, spacing: 2, [
                        flxText("\(label): \(beforeStr) → \(afterStr)", 12.5, .medium, p.textPrimary),
                        flxText(riskNote, 11, .regular, p.textSecondary)
                    ]),
                    flxSpacer()
                ]))
            }
            parts.append(flxVList(spacing: 8, diffRows).flxPad(12).craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 10, lineWidth: 0.5))
        } else {
            parts.append(flxText(prompt.reasonText, 12.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true))
        }
        if (prompt.preview?.deadmanConfirmWindowSec ?? 0) > 0 {
            parts.append(flxHList(spacing: 6, [
                CraftStatusDot(color: p.statusAmber, size: 6),
                flxText(localeStore.ui("iceberg.confirm.deadman_note"), 11.5, .regular, p.statusAmber).flxFixed(horizontal: false, vertical: true)
            ]))
        }
        if isR3 {
            let word = localeStore.ui("iceberg.confirm.r3_word")
            let phraseBind = Binding<String>(get: { st.r3PhraseInput }, set: { st.r3PhraseInput = $0; st.notifyChange() })
            parts.append(flxVList(alignment: .leading, spacing: 6, [
                flxText(localeStore.ui("iceberg.confirm.r3_prompt", params: ["word": word]), 11.5, .medium, p.statusRed),
                AnyView(TextField(word, text: phraseBind).font(flxFont(12.5, .medium)).foregroundColor(p.textPrimary))
                    .flxPlainTextField().flxPad(.horizontal, 10).flxFrame(height: 30)
                    .craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 7, lineWidth: 0.5)
            ]))
        }
        let applyLabel = (isR3 && st.r3CooldownRemaining > 0)
            ? localeStore.ui("iceberg.confirm.r3_cooldown", params: ["sec": "\(st.r3CooldownRemaining)"])
            : localeStore.ui("iceberg.confirm.apply")
        parts.append(flxHList(spacing: 8, [
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("iceberg.confirm.cancel"), height: 30, horizontalPadding: 14, palette: p) {
                viewModel.cancelIcebergModal()
            },
            CraftPrimaryButton(title: applyLabel, height: 30, horizontalPadding: 14, fontSize: 12, palette: p, disabled: !viewModel.canConfirmActiveIcebergModal) {
                flxTask { await viewModel.confirmIcebergModal() }
            }
        ]))
        return flxZList(alignment: .center, [
            AnyView(Color.black.opacity(p.isDark ? 0.45 : 0.16)).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity),
            flxVList(alignment: .leading, spacing: 14, parts).flxPad(20).flxFrame(width: 456).craftElevatedCard(palette: p, cornerRadius: 16)
        ])
    }

    @inline(never)
    static func deadManBannerOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.icebergState
        let p = palette
        if st.activeDeadMan != nil {
            return flxHList(alignment: .center, spacing: 12, [
                CraftStatusDot(color: p.statusAmber, size: 8),
                flxVList(alignment: .leading, spacing: 2, [
                    flxText(localeStore.ui("iceberg.rollback.title"), 12.5, .semibold, p.textPrimary),
                    flxText(localeStore.ui("iceberg.rollback.countdown", params: ["sec": "\(st.deadManRemainingSec)"]), 11.5, .regular, p.textSecondary, .monospaced)
                ]),
                flxSpacer(),
                CraftBorderedButton(title: localeStore.ui("iceberg.rollback.revert"), height: 28, horizontalPadding: 10, palette: p) {
                    flxTask { await viewModel.rollbackIcebergDeadMan(isAutoTimeout: false) }
                },
                CraftPrimaryButton(title: localeStore.ui("iceberg.rollback.keep"), height: 28, horizontalPadding: 12, fontSize: 12, palette: p) {
                    flxTask { await viewModel.confirmIcebergDeadMan() }
                }
            ])
            .flxPad(flxEdge(16, 11)).flxFrame(width: 480)
            .craftBoxSurface(fill: p.isDark ? Color(hex: 0x212121) : Color.white, border: p.statusAmber.opacity(0.45), radius: 12, lineWidth: 1)
            .shadow(color: Color.black.opacity(p.isDark ? 0.35 : 0.10), radius: 12, x: 0, y: 4)
            .flxPad(.top, 14)
        }
        if let notice = st.deadManStatusNotice, !notice.isEmpty {
            return flxHList(spacing: 8, [
                CraftStatusDot(color: p.textSecondary, size: 6),
                flxText(notice, 12, .medium, p.textPrimary),
                _flxPlainBtn(flxIcon("xmark", 10, .medium, p.textSecondary).flxFrame(width: 20, height: 20)) {
                    st.deadManStatusNotice = nil; st.notifyChange()
                }
            ]).flxPad(flxEdge(14, 9)).craftElevatedCard(palette: p, cornerRadius: 10).flxPad(.top, 14)
        }
        return AnyView(EmptyView())
    }

    @inline(never)
    static func undoToastOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.icebergState
        guard let toast = st.activeUndoToast else { return AnyView(EmptyView()) }
        let p = palette
        return flxHList(spacing: 10, [
            flxIcon("sparkles", 12, .medium, p.textSecondary),
            flxText(localeStore.ui("iceberg.toast.ai_done", params: ["summary": toast.summary]), 12, .medium, p.textPrimary).flxLineLimit(1),
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("iceberg.toast.undo"), height: 24, horizontalPadding: 9, palette: p) {
                flxTask { await viewModel.undoIcebergToast() }
            },
            _flxPlainBtn(flxIcon("xmark", 10, .medium, p.textSecondary).flxFrame(width: 20, height: 20)) {
                viewModel.dismissIcebergUndoToast()
            }
        ])
        .flxPad(flxEdge(12, 9)).flxFrame(width: 336, height: 44)
        .craftBoxSurface(fill: p.isDark ? Color(hex: 0x242424) : Color.white, border: p.cardBorder, radius: 10, lineWidth: 1)
        .shadow(color: Color.black.opacity(p.isDark ? 0.35 : 0.10), radius: 10, x: 0, y: 4)
        .flxHover { viewModel.setIcebergUndoToastHovered($0) }
        .flxPad(.trailing, 20).flxPad(.bottom, 20)
    }
}
