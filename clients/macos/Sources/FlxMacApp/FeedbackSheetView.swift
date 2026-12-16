// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Wave 30B minimal restrained crash notice strip rendered at top of main stage ONLY when
/// `feedback.crash_pending` returns an unhandled local sanitized crash summary (0 noise otherwise).
enum Wave30CrashBanner {
    @MainActor
    static func view(
        viewModel: AppViewModel,
        palette: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        guard let notice = viewModel.wave3031.pendingCrashNotice else {
            return AnyView(EmptyView())
        }
        return FlxHStack(spacing: 8) {
            CraftStatusDot(color: palette.statusAmber, size: 6)
            flxText(localeStore.ui("fb.crash_banner"), 12, .medium, palette.textPrimary)
                .flxLineLimit(1, trunc: .tail)
            if !notice.errorCode.isEmpty {
                flxText(notice.errorCode, 10.5, .medium, palette.textSecondary, .monospaced)
                    .flxPad(.horizontal, 6)
                    .flxFrame(height: 18)
                    .craftCapsuleBg(palette.badgeFill)
                    .ltrTechnicalField()
            }
            Spacer(minLength: 6)
            CraftBorderedButton(
                title: localeStore.ui("fb.crash_dismiss"),
                height: 24,
                horizontalPadding: 9,
                palette: palette
            ) {
                Task { await viewModel.dismissPendingCrash() }
            }
            CraftPrimaryButton(
                title: localeStore.ui("fb.crash_review"),
                height: 24,
                horizontalPadding: 10,
                fontSize: 11.5,
                palette: palette
            ) {
                viewModel.openFeedbackSheet(fromPendingCrash: true)
            }
        }
        .flxPad(.horizontal, 14)
        .flxFrame(height: 36)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
        .flxPad(.top, 10)
        .flxPad(.horizontal, 20)
    }
}

/// Wave 30B sovereign feedback sheet (`sovereign.feedback.v1`):
/// - Mandatory collapsible/expandable full sanitized plaintext preview before sending
/// - Explicit human consent checkbox (all submit buttons disabled until checked; zero silent telemetry)
/// - Three zero-barrier routes: one-click anonymous relay / pre-filled GitHub / email & copy bundle
struct FeedbackSheetView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var kind: FeedbackKind = .bug
    @State private var summary: String = ""
    @State private var contact: String = ""
    @State private var includeEnv: Bool = true
    @State private var isPreviewExpanded: Bool = true
    @State private var userConsented: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var fromCrash: Bool { viewModel.wave3031.feedbackFromPendingCrash }
    private var preview: FeedbackPreviewData? { viewModel.wave3031.feedbackPreview }
    private var isBusy: Bool { viewModel.wave3031.isLoadingFeedbackPreview || viewModel.wave3031.isSubmittingFeedback }

    private var canSubmit: Bool {
        guard userConsented, !isBusy else { return false }
        if fromCrash { return viewModel.wave3031.pendingCrashNotice != nil }
        return !summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: AnyView {
        flxErase {
            FlxVStack(alignment: .leading, spacing: 14) {
                headerRow
                FlxScroll(.vertical, showsIndicators: false) {
                    FlxVStack(alignment: .leading, spacing: 12) {
                        if fromCrash, let notice = viewModel.wave3031.pendingCrashNotice {
                            crashContextCard(notice)
                        } else {
                            composeSection
                        }
                        sanitizedPreviewSection
                        consentRow
                        if let err = viewModel.wave3031.feedbackError, !err.isEmpty {
                            flxText(err, 11.5, .medium, palette.statusRed)
                                .flxFixed(horizontal: false, vertical: true)
                        }
                    }
                }
                .flxClip()
                flxDivider(palette.hairline)
                submitActionsRow
            }
            .flxPad(20)
            .flxFrame(width: 540, height: 530)
            .flxFillBg(palette.cardSurface)
            .preferredColorScheme(themeController.preference.preferredColorScheme)
            .flxOnAppear {
                if fromCrash, preview == nil {
                    Task { await viewModel.fetchPendingCrash(); viewModel.wave3031.feedbackPreview = viewModel.wave3031.pendingCrashPreview }
                }
            }
        }
    }

    private var headerRow: AnyView {
        FlxHStack(alignment: .top, spacing: 10) {
            FlxVStack(alignment: .leading, spacing: 3) {
                flxText(localeStore.ui("fb.title"), 17, .semibold, palette.textPrimary)
                    .flxTrack(-0.25)
                flxText(localeStore.ui("fb.subtitle"), 12, .regular, palette.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            FlxBtn { viewModel.wave3031.isFeedbackSheetPresented = false } label: {
                flxIcon("xmark", 11.5, .semibold, palette.textSecondary)
                    .flxFrame(width: 26, height: 26)
                    .craftBg(palette.inputFill, radius: 7)
            }
        }
    }

    private func crashContextCard(_ notice: CrashNoticeView) -> AnyView {
        FlxVStack(alignment: .leading, spacing: 5) {
            FlxHStack(spacing: 6) {
                CraftStatusDot(color: palette.statusAmber, size: 6)
                flxText("\(notice.module) · \(notice.errorCode)", 12.5, .semibold, palette.textPrimary, .monospaced)
                    .ltrTechnicalField()
                Spacer()
                flxText(notice.appVersion, 11, .regular, palette.textTertiary, .monospaced)
                    .ltrTechnicalField()
            }
            if !notice.stackSummary.isEmpty {
                flxText(notice.stackSummary, 11, .regular, palette.textSecondary, .monospaced)
                    .flxLineLimit(3)
                    .ltrTechnicalField()
            }
        }
        .flxPad(12)
        .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 9)
    }

    private var composeSection: AnyView {
        FlxVStack(alignment: .leading, spacing: 10) {
            CraftSegmentedControl(
                options: FeedbackKind.allCases,
                selection: kind,
                label: { localeStore.ui("fb.kind.\($0.rawValue)") },
                palette: palette,
                equalWidth: true
            ) { next in
                kind = next
            }

            FlxVStack(alignment: .leading, spacing: 4) {
                TextField(localeStore.ui("fb.summary_placeholder"), text: $summary, axis: .vertical)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(12.5))
                    .flxFg(palette.textPrimary)
                    .lineLimit(3...5)
                    .flxPad(10)
                    .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 8)
            }

            TextField(localeStore.ui("fb.contact_placeholder"), text: $contact)
                .flxPlainTextField()
                .flxSetFont(flxFont(12))
                .flxFg(palette.textPrimary)
                .flxPad(flxEdge(10, 7))
                .craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8)

            FlxHStack(spacing: 8) {
                monochromeCheckButton(isChecked: includeEnv, label: localeStore.ui("fb.include_env")) {
                    includeEnv.toggle()
                }
                Spacer(minLength: 6)
                CraftBorderedButton(
                    title: localeStore.ui("fb.preview_refresh"),
                    systemImage: "eye",
                    height: 26,
                    horizontalPadding: 10,
                    palette: palette,
                    disabled: isBusy || summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ) {
                    Task { await refreshPreview() }
                }
            }
        }
    }

    private var sanitizedPreviewSection: AnyView {
        FlxVStack(alignment: .leading, spacing: 0) {
            FlxBtn {
                withAnimation(.easeInOut(duration: 0.14)) { isPreviewExpanded.toggle() }
            } label: {
                FlxHStack(spacing: 7) {
                    flxIcon(isPreviewExpanded ? "chevron.down" : "chevron.right", 10, .semibold, palette.textSecondary)
                        .flxFrame(width: 12)
                    flxText(localeStore.ui("fb.preview_title"), 12, .semibold, palette.textPrimary)
                    Spacer(minLength: 6)
                    if let pv = preview, pv.redaction.verified {
                        FlxHStack(spacing: 4) {
                            CraftStatusDot(color: palette.statusGreen, size: 5.5)
                            flxText(
                                localeStore.ui("fb.preview_verified", params: ["count": "\(pv.redaction.totalRedactions)"]),
                                10.5, .medium, palette.statusGreen
                            )
                            .flxLineLimit(1)
                        }
                    }
                }
                .flxPad(flxEdge(11, 9))
                .flxShapeRect()
            }

            if isPreviewExpanded {
                flxDivider(palette.hairline)
                if let pv = preview {
                    FlxScroll(.vertical, showsIndicators: true) {
                        flxText(pv.jsonPlaintext.isEmpty ? pv.markdownBundle : pv.jsonPlaintext, 10.5, .regular, palette.textSecondary, .monospaced)
                            .flxFixed(horizontal: false, vertical: true)
                            .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
                            .ltrTechnicalField()
                            .flxPad(10)
                    }
                    .flxFrame(height: 124)
                } else {
                    flxText(localeStore.ui("fb.preview_empty"), 11.5, .regular, palette.textTertiary)
                        .flxFixed(horizontal: false, vertical: true)
                        .flxPad(11)
                }
            }
        }
        .flxClip()
        .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 9)
    }

    private var consentRow: AnyView {
        monochromeCheckButton(isChecked: userConsented, label: localeStore.ui("fb.consent_label")) {
            userConsented.toggle()
        }
    }

    private var submitActionsRow: AnyView {
        FlxHStack(spacing: 8) {
            CraftBorderedButton(
                title: localeStore.ui("fb.copy_bundle"),
                systemImage: "doc.on.doc",
                height: 30,
                horizontalPadding: 10,
                palette: palette,
                disabled: !canSubmit
            ) {
                Task { await copyDiagnosticBundle() }
            }

            CraftBorderedButton(
                title: localeStore.ui("fb.send_email"),
                systemImage: "envelope",
                height: 30,
                horizontalPadding: 10,
                palette: palette,
                disabled: !canSubmit
            ) {
                Task { await submitVia(.mailto) }
            }

            CraftBorderedButton(
                title: localeStore.ui("fb.open_github"),
                systemImage: "arrow.up.right.square",
                height: 30,
                horizontalPadding: 10,
                palette: palette,
                disabled: !canSubmit
            ) {
                Task { await submitVia(.githubUrl) }
            }

            Spacer(minLength: 4)

            CraftPrimaryButton(
                title: localeStore.ui("fb.send_anonymous"),
                height: 30,
                horizontalPadding: 12,
                fontSize: 12,
                palette: palette,
                disabled: !canSubmit
            ) {
                Task { await submitVia(.anonymousRelay) }
            }
        }
    }

    private func monochromeCheckButton(isChecked: Bool, label: String, action: @escaping () -> Void) -> AnyView {
        FlxBtn(action: action) {
            FlxHStack(alignment: .center, spacing: 8) {
                FlxZStack {
                    flxRR(4)
                        .fill(isChecked ? palette.accent : palette.inputFill)
                        .flxFrame(width: 15, height: 15)
                        .overlay { flxRR(4).strokeBorder(isChecked ? palette.accent : palette.cardBorder, lineWidth: 1) }
                    if isChecked {
                        flxIcon("checkmark", 9, .bold, palette.textOnAccent)
                    }
                }
                flxText(label, 12, .medium, palette.textPrimary)
                    .flxFixed(horizontal: false, vertical: true)
            }
            .flxShapeRect()
        }
    }

    private func refreshPreview() async {
        _ = await viewModel.loadFeedbackPreview(
            kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact
        )
    }

    private func copyDiagnosticBundle() async {
        var pv = preview
        if pv == nil && !fromCrash {
            pv = await viewModel.loadFeedbackPreview(kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact)
        }
        guard let pv else { return }
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(pv.markdownBundle.isEmpty ? pv.jsonPlaintext : pv.markdownBundle, forType: .string)
        _ = await viewModel.submitFeedback(
            channel: .localBundle, userConsented: userConsented, kind: kind,
            summary: summary, includeEnv: includeEnv, contactOptional: contact
        )
        viewModel.showToast(localeStore.ui("fb.copied_toast"), tone: .success, page: viewModel.activePage, logToRuntime: false)
    }

    private func submitVia(_ channel: FeedbackChannel) async {
        guard let outcome = await viewModel.submitFeedback(
            channel: channel, userConsented: userConsented, kind: kind,
            summary: summary, includeEnv: includeEnv, contactOptional: contact
        ) else { return }
        if channel == .githubUrl, let raw = outcome.githubIssueUrl, let url = URL(string: raw) {
            NSWorkspace.shared.open(url)
        } else if channel == .mailto, let raw = outcome.mailtoUrl, let url = URL(string: raw) {
            NSWorkspace.shared.open(url)
        }
        viewModel.wave3031.isFeedbackSheetPresented = false
    }
}
