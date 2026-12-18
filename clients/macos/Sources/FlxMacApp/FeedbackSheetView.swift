// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Wave 30B minimal restrained crash notice strip.
enum Wave30CrashBanner {
    @MainActor
    static func view(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
        guard let notice = viewModel.wave3031.pendingCrashNotice else { return AnyView(EmptyView()) }
        var items: [AnyView] = [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("fb.crash_banner"), 12, .medium, palette.textPrimary).flxLineLimit(1, trunc: .tail)
        ]
        if !notice.errorCode.isEmpty {
            items.append(flxText(notice.errorCode, 10.5, .medium, palette.textSecondary, .monospaced)
                .flxPad(.horizontal, 6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField())
        }
        items.append(flxSpacer(6))
        items.append(CraftBorderedButton(title: localeStore.ui("fb.crash_dismiss"), height: 24, horizontalPadding: 9, palette: palette) {
            flxTask { await viewModel.dismissPendingCrash() }
        })
        items.append(CraftPrimaryButton(title: localeStore.ui("fb.crash_review"), height: 24, horizontalPadding: 10, fontSize: 11.5, palette: palette) {
            viewModel.openFeedbackSheet(fromPendingCrash: true)
        })
        return flxHList(spacing: 8, items).flxPad(.horizontal, 14).flxFrame(height: 36)
            .craftElevatedCard(palette: palette, cornerRadius: 10).flxPad(.top, 10).flxPad(.horizontal, 20)
    }
}

/// 1-step direct feedback form (`Bug / Suggestion / Other` -> 1-sentence description -> `Send Feedback`).
/// Diagnostics checkbox defaults ON with on-demand `View` preview disclosure; automatic local + daemon redaction runs on send.
struct FeedbackFormView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var embeddedInSettings: Bool = false

    @State private var kind: FeedbackKind = .bug
    @State private var summary: String = ""
    @State private var contact: String = ""
    @State private var includeEnv: Bool = true
    @State private var isPreviewExpanded: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var fromCrash: Bool { !embeddedInSettings && viewModel.wave3031.feedbackFromPendingCrash }
    private var preview: FeedbackPreviewData? { viewModel.wave3031.feedbackPreview }
    private var isBusy: Bool { viewModel.wave3031.isLoadingFeedbackPreview || viewModel.wave3031.isSubmittingFeedback }
    private var canSubmit: Bool {
        guard !isBusy else { return false }
        return fromCrash ? (viewModel.wave3031.pendingCrashNotice != nil) : !summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: AnyView {
        var rows: [AnyView] = [
            (fromCrash ? viewModel.wave3031.pendingCrashNotice.map { crashContextCard($0) } : nil) ?? composeSection
        ]
        if isPreviewExpanded && (includeEnv || fromCrash) {
            rows.append(sanitizedPreviewBlock)
        }
        if let err = viewModel.wave3031.feedbackError, !err.isEmpty {
            rows.append(flxText(err, 11.5, .medium, palette.statusRed).flxFixed(horizontal: false, vertical: true))
        }
        if embeddedInSettings {
            rows.append(primarySendRow)
            rows.append(flxDivider(palette.hairline))
            rows.append(subtleSecondaryLinksRow)
            return flxVList(alignment: .leading, spacing: 12, rows)
                .flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)
        }
        return flxVList(alignment: .leading, spacing: 14, [
            headerRow,
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 12, rows)).flxClip(),
            flxDivider(palette.hairline),
            flxHList(spacing: 12, [subtleSecondaryLinksRow, flxSpacer(8), primarySendButton])
        ])
        .flxPad(20).flxFrame(width: 520, height: 420).flxFillBg(palette.cardSurface)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .flxOnAppear {
            if fromCrash, preview == nil {
                flxTask { await viewModel.fetchPendingCrash(); viewModel.wave3031.feedbackPreview = viewModel.wave3031.pendingCrashPreview }
            }
        }
    }

    private var headerRow: AnyView {
        flxHList(alignment: .top, spacing: 10, [
            flxVList(alignment: .leading, spacing: 3, [
                flxText(localeStore.ui("fb.title"), 17, .semibold, palette.textPrimary).flxTrack(-0.25),
                flxText(localeStore.ui("fb.subtitle"), 12, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
            ]),
            flxSpacer(8),
            _flxPlainBtn(flxIcon("xmark", 11.5, .semibold, palette.textSecondary).flxFrame(width: 26, height: 26).craftBg(palette.inputFill, radius: 7)) {
                viewModel.wave3031.isFeedbackSheetPresented = false
            }
        ])
    }

    private func crashContextCard(_ notice: CrashNoticeView) -> AnyView {
        var rows: [AnyView] = [
            flxHList(spacing: 6, [
                CraftStatusDot(color: palette.statusAmber, size: 6),
                flxText("\(notice.module) · \(notice.errorCode)", 12.5, .semibold, palette.textPrimary, .monospaced).ltrTechnicalField(),
                flxSpacer(),
                flxText(notice.appVersion, 11, .regular, palette.textTertiary, .monospaced).ltrTechnicalField()
            ])
        ]
        if !notice.stackSummary.isEmpty {
            rows.append(flxText(notice.stackSummary, 11, .regular, palette.textSecondary, .monospaced).flxLineLimit(3).ltrTechnicalField())
        }
        return flxVList(alignment: .leading, spacing: 5, rows).flxPad(12).craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 9)
    }

    private var composeSection: AnyView {
        let all = FeedbackKind.allCases
        let idx = all.firstIndex(of: kind) ?? 0
        var diagRow: [AnyView] = [
            monochromeCheckButton(isChecked: includeEnv, label: localeStore.ui("fb.include_env")) {
                includeEnv.toggle()
                if !includeEnv { isPreviewExpanded = false }
            }
        ]
        if includeEnv {
            diagRow.append(_flxPlainBtn(
                flxText(localeStore.ui(isPreviewExpanded ? "fb.hide_diagnostics" : "fb.view_diagnostics"), 11.5, .medium, palette.textSecondary)
                    .flxPad(.horizontal, 6).flxFrame(height: 22)
            ) {
                toggleDiagnosticsPreview()
            })
        }
        diagRow.append(flxSpacer(4))
        return flxVList(alignment: .leading, spacing: 10, [
            flxSegmented(labels: all.map { localeStore.ui("fb.kind.\($0.rawValue)") }, selected: idx, palette: palette, equalWidth: true) { kind = all[$0] },
            AnyView(TextField(localeStore.ui("fb.summary_placeholder"), text: $summary, axis: .vertical).lineLimit(3...6))
                .flxPlainTextField().flxSetFont(flxFont(12.5)).flxFg(palette.textPrimary)
                .flxPad(10).craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 8),
            TextField(localeStore.ui("fb.contact_placeholder"), text: $contact)
                .flxPlainTextField().flxSetFont(flxFont(12)).flxFg(palette.textPrimary)
                .flxPad(flxEdge(10, 7)).craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8),
            flxHList(alignment: .center, spacing: 6, diagRow)
        ])
    }

    private var sanitizedPreviewBlock: AnyView {
        var hdrItems: [AnyView] = [
            flxText(localeStore.ui("fb.preview_title"), 11.5, .medium, palette.textSecondary),
            flxSpacer(6)
        ]
        if let pv = preview, pv.redaction.verified {
            hdrItems.append(flxHList(spacing: 4, [
                CraftStatusDot(color: palette.statusGreen, size: 5),
                flxText(localeStore.ui("fb.preview_verified", params: ["count": "\(pv.redaction.totalRedactions)"]), 10.5, .medium, palette.statusGreen).flxLineLimit(1)
            ]))
        }
        var rows: [AnyView] = [flxHList(spacing: 6, hdrItems).flxPad(flxEdge(11, 8)), flxDivider(palette.hairline)]
        if let pv = preview {
            rows.append(flxScroll(.vertical, indicators: true,
                flxText(pv.jsonPlaintext.isEmpty ? pv.markdownBundle : pv.jsonPlaintext, 10.5, .regular, palette.textSecondary, .monospaced)
                    .flxFixed(horizontal: false, vertical: true).flxFlexFrame(maxWidth: .infinity, alignment: .leading).ltrTechnicalField().flxPad(10)
            ).flxFrame(height: 112))
        } else {
            let safeDraft = AppViewModel.sanitizeFeedbackText(summary.trimmingCharacters(in: .whitespacesAndNewlines))
            let previewText = safeDraft.isEmpty ? localeStore.ui("fb.preview_empty") : safeDraft
            rows.append(flxText(previewText, 11, .regular, palette.textTertiary, .monospaced)
                .flxFixed(horizontal: false, vertical: true).flxPad(10))
        }
        return flxVList(alignment: .leading, spacing: 0, rows).flxClip()
            .craftBoxSurface(fill: palette.cardSecondary, border: palette.hairline, radius: 9)
    }

    private var primarySendButton: AnyView {
        CraftPrimaryButton(title: localeStore.ui("fb.send_now"), height: 32, horizontalPadding: 16, fontSize: 12.5, palette: palette, disabled: !canSubmit) {
            flxTask { await submitVia(.anonymousRelay) }
        }
    }

    private var primarySendRow: AnyView {
        flxHList(spacing: 8, [flxSpacer(), primarySendButton])
    }

    private var subtleSecondaryLinksRow: AnyView {
        let enabled = canSubmit
        func subtleLink(_ key: String, action: @escaping () -> Void) -> AnyView {
            _flxPlainBtn(
                flxText(localeStore.ui(key), 11.5, .regular, palette.textTertiary)
                    .flxOpacity(enabled ? 1.0 : 0.45),
                action: action
            ).flxDisabled(!enabled)
        }
        return flxHList(spacing: 12, [
            subtleLink("fb.link_copy") { flxTask { await copyDiagnosticBundle() } },
            flxText("·", 11, .regular, palette.textTertiary.opacity(0.6)),
            subtleLink("fb.link_email") { flxTask { await submitVia(.mailto) } },
            flxText("·", 11, .regular, palette.textTertiary.opacity(0.6)),
            subtleLink("fb.link_github") { flxTask { await submitVia(.githubUrl) } },
            flxSpacer()
        ])
    }

    private func monochromeCheckButton(isChecked: Bool, label: String, action: @escaping () -> Void) -> AnyView {
        var boxItems: [AnyView] = [
            AnyView(flxRR(4).fill(isChecked ? palette.accent : palette.inputFill).flxFrame(width: 15, height: 15)
                .overlay { flxRR(4).strokeBorder(isChecked ? palette.accent : palette.cardBorder, lineWidth: 1) })
        ]
        if isChecked { boxItems.append(flxIcon("checkmark", 9, .bold, palette.textOnAccent)) }
        return _flxPlainBtn(
            flxHList(alignment: .center, spacing: 8, [
                flxZList(boxItems),
                flxText(label, 12, .medium, palette.textPrimary).flxFixed(horizontal: false, vertical: true)
            ]).flxShapeRect(),
            action: action
        )
    }

    private func toggleDiagnosticsPreview() {
        withAnimation(.easeInOut(duration: 0.14)) { isPreviewExpanded.toggle() }
        if isPreviewExpanded && !fromCrash {
            let trimmed = summary.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                flxTask { _ = await viewModel.loadFeedbackPreview(kind: kind, summary: AppViewModel.sanitizeFeedbackText(trimmed), includeEnv: includeEnv, contactOptional: contact) }
            }
        }
    }

    private func copyDiagnosticBundle() async {
        let safeSummary = AppViewModel.sanitizeFeedbackText(summary.trimmingCharacters(in: .whitespacesAndNewlines))
        var pv = preview
        if pv == nil && !fromCrash && !safeSummary.isEmpty {
            pv = await viewModel.loadFeedbackPreview(kind: kind, summary: safeSummary, includeEnv: includeEnv, contactOptional: contact)
        }
        let text = pv.map { $0.markdownBundle.isEmpty ? $0.jsonPlaintext : $0.markdownBundle } ?? safeSummary
        guard !text.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        _ = await viewModel.submitFeedbackOneStep(channel: .localBundle, kind: kind, summary: safeSummary, includeEnv: includeEnv, contactOptional: contact)
        viewModel.showToast(localeStore.ui("fb.copied_toast"), tone: .success, page: viewModel.activePage, logToRuntime: false)
    }

    private func submitVia(_ channel: FeedbackChannel) async {
        guard let outcome = await viewModel.submitFeedbackOneStep(channel: channel, kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact) else { return }
        if channel == .githubUrl, let raw = outcome.githubIssueUrl, let url = URL(string: raw) { NSWorkspace.shared.open(url) }
        else if channel == .mailto, let raw = outcome.mailtoUrl, let url = URL(string: raw) { NSWorkspace.shared.open(url) }
        if embeddedInSettings {
            summary = ""; isPreviewExpanded = false; viewModel.wave3031.feedbackPreview = nil
        } else {
            viewModel.wave3031.isFeedbackSheetPresented = false
        }
    }
}

/// Modal wrapper for crash-banner triggered feedback sheet.
struct FeedbackSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: AnyView {
        AnyView(FeedbackFormView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, embeddedInSettings: false))
    }
}
