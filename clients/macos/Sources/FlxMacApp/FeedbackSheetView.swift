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

/// Shared `sovereign.feedback.v1` form used both inline in `Settings -> Feedback`
/// and inside the crash-banner `FeedbackSheetView` modal (zero duplicated logic).
struct FeedbackFormView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var embeddedInSettings: Bool = false

    @State private var kind: FeedbackKind = .bug
    @State private var summary: String = ""
    @State private var contact: String = ""
    @State private var includeEnv: Bool = true
    @State private var isPreviewExpanded: Bool = true
    @State private var userConsented: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var fromCrash: Bool { !embeddedInSettings && viewModel.wave3031.feedbackFromPendingCrash }
    private var preview: FeedbackPreviewData? { viewModel.wave3031.feedbackPreview }
    private var isBusy: Bool { viewModel.wave3031.isLoadingFeedbackPreview || viewModel.wave3031.isSubmittingFeedback }
    private var canSubmit: Bool {
        guard userConsented, !isBusy else { return false }
        return fromCrash ? (viewModel.wave3031.pendingCrashNotice != nil) : !summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    var body: AnyView {
        var rows: [AnyView] = [
            (fromCrash ? viewModel.wave3031.pendingCrashNotice.map { crashContextCard($0) } : nil) ?? composeSection,
            sanitizedPreviewSection,
            monochromeCheckButton(isChecked: userConsented, label: localeStore.ui("fb.consent_label")) { userConsented.toggle() }
        ]
        if let err = viewModel.wave3031.feedbackError, !err.isEmpty {
            rows.append(flxText(err, 11.5, .medium, palette.statusRed).flxFixed(horizontal: false, vertical: true))
        }
        if embeddedInSettings {
            rows.append(flxDivider(palette.hairline))
            rows.append(submitActionsRow)
            return flxVList(alignment: .leading, spacing: 12, rows)
                .flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)
        }
        return flxVList(alignment: .leading, spacing: 14, [
            headerRow,
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 12, rows)).flxClip(),
            flxDivider(palette.hairline),
            submitActionsRow
        ])
        .flxPad(20).flxFrame(width: 540, height: 530).flxFillBg(palette.cardSurface)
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
        return flxVList(alignment: .leading, spacing: 10, [
            flxSegmented(labels: all.map { localeStore.ui("fb.kind.\($0.rawValue)") }, selected: idx, palette: palette, equalWidth: true) { kind = all[$0] },
            AnyView(TextField(localeStore.ui("fb.summary_placeholder"), text: $summary, axis: .vertical).lineLimit(3...5))
                .flxPlainTextField().flxSetFont(flxFont(12.5)).flxFg(palette.textPrimary)
                .flxPad(10).craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 8),
            TextField(localeStore.ui("fb.contact_placeholder"), text: $contact)
                .flxPlainTextField().flxSetFont(flxFont(12)).flxFg(palette.textPrimary)
                .flxPad(flxEdge(10, 7)).craftBoxSurface(fill: palette.inputFill, border: palette.hairline, radius: 8),
            flxHList(spacing: 8, [
                monochromeCheckButton(isChecked: includeEnv, label: localeStore.ui("fb.include_env")) { includeEnv.toggle() },
                flxSpacer(6),
                CraftBorderedButton(
                    title: localeStore.ui("fb.preview_refresh"), systemImage: "eye", height: 26, horizontalPadding: 10, palette: palette,
                    disabled: isBusy || summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ) { flxTask { await refreshPreview() } }
            ])
        ])
    }

    private var sanitizedPreviewSection: AnyView {
        var hdrItems: [AnyView] = [
            flxIcon(isPreviewExpanded ? "chevron.down" : "chevron.right", 10, .semibold, palette.textSecondary).flxFrame(width: 12),
            flxText(localeStore.ui("fb.preview_title"), 12, .semibold, palette.textPrimary),
            flxSpacer(6)
        ]
        if let pv = preview, pv.redaction.verified {
            hdrItems.append(flxHList(spacing: 4, [
                CraftStatusDot(color: palette.statusGreen, size: 5.5),
                flxText(localeStore.ui("fb.preview_verified", params: ["count": "\(pv.redaction.totalRedactions)"]), 10.5, .medium, palette.statusGreen).flxLineLimit(1)
            ]))
        }
        var rows: [AnyView] = [
            _flxPlainBtn(flxHList(spacing: 7, hdrItems).flxPad(flxEdge(11, 9)).flxShapeRect()) {
                withAnimation(.easeInOut(duration: 0.14)) { isPreviewExpanded.toggle() }
            }
        ]
        if isPreviewExpanded {
            rows.append(flxDivider(palette.hairline))
            if let pv = preview {
                rows.append(flxScroll(.vertical, indicators: true,
                    flxText(pv.jsonPlaintext.isEmpty ? pv.markdownBundle : pv.jsonPlaintext, 10.5, .regular, palette.textSecondary, .monospaced)
                        .flxFixed(horizontal: false, vertical: true).flxFlexFrame(maxWidth: .infinity, alignment: .leading).ltrTechnicalField().flxPad(10)
                ).flxFrame(height: 124))
            } else {
                rows.append(flxText(localeStore.ui("fb.preview_empty"), 11.5, .regular, palette.textTertiary).flxFixed(horizontal: false, vertical: true).flxPad(11))
            }
        }
        return flxVList(alignment: .leading, spacing: 0, rows).flxClip().craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 9)
    }

    private var submitActionsRow: AnyView {
        flxHList(spacing: 8, [
            CraftBorderedButton(title: localeStore.ui("fb.copy_bundle"), systemImage: "doc.on.doc", height: 30, horizontalPadding: 10, palette: palette, disabled: !canSubmit) {
                flxTask { await copyDiagnosticBundle() }
            },
            CraftBorderedButton(title: localeStore.ui("fb.send_email"), systemImage: "envelope", height: 30, horizontalPadding: 10, palette: palette, disabled: !canSubmit) {
                flxTask { await submitVia(.mailto) }
            },
            CraftBorderedButton(title: localeStore.ui("fb.open_github"), systemImage: "arrow.up.right.square", height: 30, horizontalPadding: 10, palette: palette, disabled: !canSubmit) {
                flxTask { await submitVia(.githubUrl) }
            },
            flxSpacer(4),
            CraftPrimaryButton(title: localeStore.ui("fb.send_anonymous"), height: 30, horizontalPadding: 12, fontSize: 12, palette: palette, disabled: !canSubmit) {
                flxTask { await submitVia(.anonymousRelay) }
            }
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

    private func refreshPreview() async {
        _ = await viewModel.loadFeedbackPreview(kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact)
    }

    private func copyDiagnosticBundle() async {
        var pv = preview
        if pv == nil && !fromCrash { pv = await viewModel.loadFeedbackPreview(kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact) }
        guard let pv else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(pv.markdownBundle.isEmpty ? pv.jsonPlaintext : pv.markdownBundle, forType: .string)
        _ = await viewModel.submitFeedback(channel: .localBundle, userConsented: userConsented, kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact)
        viewModel.showToast(localeStore.ui("fb.copied_toast"), tone: .success, page: viewModel.activePage, logToRuntime: false)
    }

    private func submitVia(_ channel: FeedbackChannel) async {
        guard let outcome = await viewModel.submitFeedback(channel: channel, userConsented: userConsented, kind: kind, summary: summary, includeEnv: includeEnv, contactOptional: contact) else { return }
        if channel == .githubUrl, let raw = outcome.githubIssueUrl, let url = URL(string: raw) { NSWorkspace.shared.open(url) }
        else if channel == .mailto, let raw = outcome.mailtoUrl, let url = URL(string: raw) { NSWorkspace.shared.open(url) }
        if embeddedInSettings {
            summary = ""; userConsented = false; viewModel.wave3031.feedbackPreview = nil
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
