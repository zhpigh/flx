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
            palette.dot(29),
            palette.u(localeStore, _Uk.fb_crash_banner, _fs(24, 1, 21)).flxLineLimit(1, trunc: .tail)
        ]
        if !notice.errorCode.isEmpty {
            items.append(palette.m(notice.errorCode, _fs(21, 1, 22))
                .flxPadH(6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField())
        }
        items.append(flxSpacer(6))
        items.append(palette.ubt(localeStore, _Uk.fb_crash_dismiss, nil, _bf(24, 9, 24, false, false)) { await viewModel.dismissPendingCrash() })
        items.append(palette.upb(localeStore, _Uk.fb_crash_review, nil, _bf(24, 10, 23, false, false)) {
            viewModel.openFeedbackSheet(fromPendingCrash: true)
        })
        return flxHL(8, items).flxPadH(14).flxFrame(height: 36)
            .craftElevatedCard(palette: palette, cornerRadius: 10).flxPad(.top, 10).flxPadH(20)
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
        return fromCrash ? (viewModel.wave3031.pendingCrashNotice != nil) : !_flxTrim(summary).isEmpty
    }

    var body: AnyView {
        var rows: [AnyView] = [
            (fromCrash ? viewModel.wave3031.pendingCrashNotice.map { crashContextCard($0) } : nil) ?? composeSection
        ]
        if isPreviewExpanded && (includeEnv || fromCrash) {
            rows.append(sanitizedPreviewBlock)
        }
        if let err = viewModel.wave3031.feedbackError, !err.isEmpty {
            rows.append(palette.t(err, _fs(23, 1, 30, 2)))
        }
        if embeddedInSettings {
            rows.append(primarySendRow)
            rows.append(palette.div())
            rows.append(subtleSecondaryLinksRow)
            return flxVL(12, rows)
                .flxCard(palette, 16, 16)
        }
        return flxV4(14, headerRow, flxScroll(.vertical, indicators: false, flxVL(12, rows)).flxClip(), palette.div(), flxH3(12, subtleSecondaryLinksRow, flxSpacer(8), primarySendButton))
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
            flxV2(3, palette.u(localeStore, _Uk.fb_title, _fs(34, 2, 21)).flxTrack(-0.25), palette.u(localeStore, _Uk.fb_subtitle, _fs(24, 0, 22, 2))),
            flxSpacer(8),
            _flxPlainBtn(palette.ic("xmark", _fs(23, 2, 22)).flxFrame(width: 26, height: 26).flxBg(palette, 9, 7)) {
                viewModel.wave3031.isFeedbackSheetPresented = false
            }
        ])
    }

    private func crashContextCard(_ notice: CrashNoticeView) -> AnyView {
        var rows: [AnyView] = [
            flxH4(6, palette.dot(29), palette.m("\(notice.module) · \(notice.errorCode)", _fs(25, 2, 21, 4)), flxSpacer(), palette.m(notice.appVersion, _fs(22, 0, 23, 4)))
        ]
        if !notice.stackSummary.isEmpty {
            rows.append(palette.m(notice.stackSummary, _fs(22, 0, 22)).flxLineLimit(3).ltrTechnicalField())
        }
        return flxVL(5, rows).flxPad(12).flxBox(palette, 9, 6, 9)
    }

    private var composeSection: AnyView {
        let all = FeedbackKind.allCases
        let idx = all.firstIndex(of: kind) ?? 0
        var diagRow: [AnyView] = [
            monochromeCheckButton(isChecked: includeEnv, label: localeStore.ui(_Uk.fb_include_env)) {
                includeEnv.toggle()
                if !includeEnv { isPreviewExpanded = false }
            }
        ]
        if includeEnv {
            diagRow.append(_flxPlainBtn(
                palette.u(localeStore, isPreviewExpanded ? "fb.hide_diagnostics" : "fb.view_diagnostics", _fs(23, 1, 22))
                    .flxPadH(6).flxFrame(height: 22)
            ) {
                toggleDiagnosticsPreview()
            })
        }
        diagRow.append(flxSpacer(4))
        return flxV4(10, flxSegmented(labels: all.map { localeStore.ui("fb.kind.\($0.rawValue)") }, selected: idx, palette: palette, equalWidth: true) { kind = all[$0] }, AnyView(TextField(localeStore.ui(_Uk.fb_summary_placeholder), text: $summary, axis: .vertical).lineLimit(3...6))
                .flxPlainTextField().flxSetFont(flxFont(12.5)).flxFg(palette.textPrimary)
                .flxPad(10).flxBox(palette, 9, 5, 8), flxTextField(localeStore.ui(_Uk.fb_contact_placeholder), text: $contact, color: palette.textPrimary)
                .flxPad(10, 7).flxBox(palette, 9, 6, 8), flxHL(6, diagRow))
    }

    private var sanitizedPreviewBlock: AnyView {
        var hdrItems: [AnyView] = [
            palette.u(localeStore, _Uk.fb_preview_title, _fs(23, 1, 22)),
            flxSpacer(6)
        ]
        if let pv = preview, pv.redaction.verified {
            hdrItems.append(flxH2(4, palette.dot(28, 5), palette.t(localeStore.ui(_Uk.fb_preview_verified, "count", "\(pv.redaction.totalRedactions)"), _fs(21, 1, 28, 1))))
        }
        var rows: [AnyView] = [flxHL(6, hdrItems).flxPad(11, 8), palette.div()]
        if let pv = preview {
            rows.append(flxScroll(.vertical, indicators: true,
                palette.m(pv.jsonPlaintext.isEmpty ? pv.markdownBundle : pv.jsonPlaintext, _fs(21, 0, 22))
                    .flxWrap().flxFillWLead().ltrTechnicalField().flxPad(10)
            ).flxFrame(height: 112))
        } else {
            let safeDraft = AppViewModel.sanitizeFeedbackText(_flxTrim(summary))
            let previewText = safeDraft.isEmpty ? localeStore.ui(_Uk.fb_preview_empty) : safeDraft
            rows.append(palette.m(previewText, _fs(22, 0, 23))
                .flxWrap().flxPad(10))
        }
        return flxVL(0, rows).flxClip()
            .flxBg(palette, 4, 8)
    }

    private var primarySendButton: AnyView {
        palette.upbt(localeStore, "fb.send_now", nil, _bf(32, 16, 25, false, !canSubmit)) { await submitVia(.anonymousRelay) }
    }

    private var primarySendRow: AnyView {
        flxH2(8, flxSpacer(), primarySendButton)
    }

    private var subtleSecondaryLinksRow: AnyView {
        let enabled = canSubmit
        func subtleLink(_ key: String, action: @escaping () -> Void) -> AnyView {
            _flxPlainBtn(
                palette.u(localeStore, key, _fs(23, 0, 23))
                    .flxOpacity(enabled ? 1.0 : 0.45),
                action: action
            ).flxDisabled(!enabled)
        }
        return flxHL(12, [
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
                .overlay { flxRR(4).strokeBorder(isChecked ? palette.accent : palette.cardBorder, lineWidth: 0.5) })
        ]
        if isChecked { boxItems.append(palette.ic("checkmark", _fs(18, 3, 27))) }
        return _flxPlainBtn(
            flxH2(8, flxZList(boxItems), palette.t(label, _fs(24, 1, 21, 2))).flxShapeRect(),
            action: action
        )
    }

    private func toggleDiagnosticsPreview() {
        withAnimation(.easeInOut(duration: 0.14)) { isPreviewExpanded.toggle() }
        if isPreviewExpanded && !fromCrash {
            let trimmed = _flxTrim(summary)
            if !trimmed.isEmpty {
                flxTask { _ = await viewModel.loadFeedbackPreview(kind: kind, summary: AppViewModel.sanitizeFeedbackText(trimmed), includeEnv: includeEnv, contactOptional: contact) }
            }
        }
    }

    private func copyDiagnosticBundle() async {
        let safeSummary = AppViewModel.sanitizeFeedbackText(_flxTrim(summary))
        var pv = preview
        if pv == nil && !fromCrash && !safeSummary.isEmpty {
            pv = await viewModel.loadFeedbackPreview(kind: kind, summary: safeSummary, includeEnv: includeEnv, contactOptional: contact)
        }
        let text = pv.map { $0.markdownBundle.isEmpty ? $0.jsonPlaintext : $0.markdownBundle } ?? safeSummary
        guard !text.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        _ = await viewModel.submitFeedbackOneStep(channel: .localBundle, kind: kind, summary: safeSummary, includeEnv: includeEnv, contactOptional: contact)
        viewModel.showToast(localeStore.ui(_Uk.fb_copied_toast), tone: .success, page: viewModel.activePage, logToRuntime: false)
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
@MainActor @inline(never)
func FeedbackSheetView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    AnyView(FeedbackFormView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, embeddedInSettings: false))
}
