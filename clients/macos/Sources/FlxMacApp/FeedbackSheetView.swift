// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI
import UniformTypeIdentifiers

/// Minimal restrained crash notice strip.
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

/// V1 Zero-Tab `反馈与建议` Modal matching `flx-design.html` 100%:
/// - Zero category tabs (single textarea: `说说遇到的问题，或任何建议与想法…`)
/// - `+ 添加截图` (supports file picker AND `Cmd+V` clipboard image paste, up to 4) + `联系方式（选填）`
/// - `附带基础运行信息` with inline `查看` diagnostics preview & toggle switch (defaults ON)
/// - Subtle community links (`GitHub · 交流群 · 邮件`) + right-aligned `取消` / `发送`
struct FeedbackFormView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore
    var embeddedInSettings: Bool = false

    @State private var summary: String = ""
    @State private var contact: String = ""
    @State private var includeEnv: Bool = true
    @State private var isPreviewExpanded: Bool = false
    @State private var submitted: Bool = false

    private var palette: FlxCraftPalette { FlxCraftPalette.resolve(themeController.resolvedTheme) }
    private var fromCrash: Bool { !embeddedInSettings && viewModel.wave3031.feedbackFromPendingCrash }
    private var preview: FeedbackPreviewData? { viewModel.wave3031.feedbackPreview }
    private var isBusy: Bool { viewModel.wave3031.isLoadingFeedbackPreview || viewModel.wave3031.isSubmittingFeedback }
    private var screenshots: [String] { viewModel.v1State.feedbackScreenshots }
    private var canSubmit: Bool {
        guard !isBusy else { return false }
        return fromCrash ? (viewModel.wave3031.pendingCrashNotice != nil) : (!_flxTrim(summary).isEmpty || !screenshots.isEmpty)
    }

    var body: AnyView {
        let p = palette
        if submitted {
            return flxV3(12,
                headerRow,
                flxVC3(10,
                    p.ic("checkmark.circle.fill", _fs(64, 1, 28)),
                    p.t(V1Copy.t(localeStore, "感谢你的反馈"), _fs(30, 2, 21)),
                    p.t(V1Copy.t(localeStore, "我们已收到这条内容，会尽快查看并持续改进。"), _fs(24, 0, 22)).flxTextAlign(.center)
                ).flxFlexFrame(maxWidth: .infinity).flxPad(16, 26),
                flxH2(8, flxSpacer(), p.pb(V1Copy.t(localeStore, "好的"), nil, _bf(30, 18, 24, false, false)) {
                    submitted = false; viewModel.wave3031.isFeedbackSheetPresented = false
                })
            ).flxPad(20).flxFrame(width: 500).flxFillBg(p.cardSurface)
                .preferredColorScheme(themeController.preference.preferredColorScheme).flxAny()
        }

        var rows: [AnyView] = [
            (fromCrash ? viewModel.wave3031.pendingCrashNotice.map { crashContextCard($0) } : nil) ?? composeSection
        ]
        if let err = viewModel.wave3031.feedbackError, !err.isEmpty {
            rows.append(p.t(err, _fs(23, 1, 30, 2)))
        }
        if embeddedInSettings {
            rows.append(flxH3(8, communityLinksRow, flxSpacer(), primarySendButton))
            return flxVL(12, rows).flxCard(p, 16, 16)
        }
        let pasteShortcut = AnyView(
            Button("") { pasteScreenshotFromClipboard() }
                .keyboardShortcut("v", modifiers: [.command])
                .opacity(0).frame(width: 0, height: 0)
        )
        return flxZList(alignment: .center, [
            flxV4(14,
                headerRow,
                flxVL(12, rows),
                p.div(),
                flxH4(8, communityLinksRow, flxSpacer(6), p.b(V1Copy.t(localeStore, "取消"), nil, _bf(30, 14, 24, false, false)) {
                    viewModel.wave3031.isFeedbackSheetPresented = false
                }, primarySendButton)
            ).flxPad(20).flxFrame(width: 520).flxFillBg(p.cardSurface),
            pasteShortcut
        ])
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .flxOnAppear {
            if fromCrash, preview == nil {
                flxTask { await viewModel.fetchPendingCrash(); viewModel.wave3031.feedbackPreview = viewModel.wave3031.pendingCrashPreview }
            }
        }
    }

    private var headerRow: AnyView {
        flxH3(10,
            palette.t(V1Copy.t(localeStore, "反馈与建议"), _fs(32, 2, 21)).flxTrack(-0.25),
            flxSpacer(8),
            _flxPlainBtn(palette.ic("xmark", _fs(22, 2, 22)).flxFrame(width: 26, height: 26)) {
                viewModel.wave3031.isFeedbackSheetPresented = false
            }
        )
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
        let p = palette
        let modeName = !viewModel.isProtectedActive ? V1Copy.t(localeStore, "未开启") : localeStore.ui("home.mode.\((viewModel.status?.mode ?? .rule).rawValue)")
        var attachItems: [AnyView] = [
            p.b(screenshots.isEmpty ? V1Copy.t(localeStore, "+ 添加截图") : V1Copy.f(localeStore, "+ 添加截图 ({0}/4)", "\(screenshots.count)"), "photo", _bf(26, 9, 22, false, screenshots.count >= 4)) {
                chooseOrPasteScreenshot()
            }.flxHelp(V1Copy.t(localeStore, "选择图片，或直接按 ⌘V 粘贴截图"))
        ]
        for (idx, shot) in screenshots.enumerated() {
            attachItems.append(
                flxH2(4,
                    p.t(shot, _fs(20, 0, 22, 1)),
                    _flxPlainBtn(p.ic("xmark", _fs(17, 2, 23))) {
                        viewModel.v1State.feedbackScreenshots.remove(at: idx); viewModel.v1State.notifyChange()
                    }
                ).flxPad(6, 3).flxBg(p, 10, 5)
            )
        }
        let diagHeader = flxH4(8,
            flxV2(1,
                p.t(V1Copy.t(localeStore, "附带基础运行信息"), _fs(24, 1, 21)),
                p.t(V1Copy.t(localeStore, "仅含版本、系统与异常记录，不含账号密码或浏览记录"), _fs(21, 0, 23, 1))
            ).flxFillWLead(),
            flxSpacer(4),
            _flxPlainBtn(p.t(V1Copy.t(localeStore, isPreviewExpanded ? "收起" : "查看"), _fs(22, 1, 22)).flxPadH(6).flxFrame(height: 22)) {
                toggleDiagnosticsPreview()
            },
            CraftToggleSwitch(isOn: includeEnv, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: V1Copy.t(localeStore, "附带基础运行信息")) { next in
                includeEnv = next
                if !next { isPreviewExpanded = false }
            }
        )
        var diagItems: [AnyView] = [diagHeader]
        let versionText = (Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String).map { "v\($0)" } ?? "v1.0.1"
        if isPreviewExpanded && includeEnv {
            diagItems.append(
                flxV2(6,
                    flxH2(16,
                        flxH3(6, p.t(V1Copy.t(localeStore, "软件版本"), _fs(21, 0, 23)), flxSpacer(4), p.m(versionText, _fs(21, 0, 21, 4))),
                        flxH3(6, p.t(V1Copy.t(localeStore, "系统环境"), _fs(21, 0, 23)), flxSpacer(4), p.t("macOS", _fs(21, 0, 21)))
                    ),
                    flxH2(16,
                        flxH3(6, p.t(V1Copy.t(localeStore, "代理模式"), _fs(21, 0, 23)), flxSpacer(4), p.t(modeName, _fs(21, 0, 21))),
                        flxH3(6, p.t(V1Copy.t(localeStore, "隐私保护"), _fs(21, 0, 23)), flxSpacer(4), p.t(V1Copy.t(localeStore, "已隐藏敏感信息"), _fs(21, 1, 28)))
                    )
                ).flxPad(10, 8).craftElevatedCard(palette: p, cornerRadius: 7)
            )
        }
        return flxV3(10,
            AnyView(TextField(V1Copy.t(localeStore, "说说遇到的问题，或任何建议与想法…"), text: $summary, axis: .vertical).lineLimit(4...7))
                .flxPlainTextField().flxSetFont(flxFont(13)).flxFg(p.textPrimary)
                .flxPad(11).flxBox(p, 9, 5, 8),
            flxH3(8,
                flxHL(6, attachItems).flxFillWLead(),
                flxSpacer(4),
                flxTextField(V1Copy.t(localeStore, "联系方式（选填）"), text: $contact, size: 12, color: p.textPrimary)
                    .flxPad(9, 5).flxFrame(width: 176).flxBox(p, 9, 5, 7)
            ),
            flxVL(8, diagItems).flxPad(11, 9).flxBox(p, 4, 5, 9)
        )
    }

    private var primarySendButton: AnyView {
        palette.pbt(V1Copy.t(localeStore, "发送"), nil, _bf(30, 16, 24, false, !canSubmit)) { await submitFeedback() }
    }

    private var communityLinksRow: AnyView {
        flxHL(8, [
            _flxPlainBtn(palette.t("GitHub", _fs(22, 0, 22))) {
                if let url = URL(string: "https://github.com/zhpigh/flx") { NSWorkspace.shared.open(url) }
            },
            palette.t("·", _fs(22, 0, 23)),
            _flxPlainBtn(palette.t(V1Copy.t(localeStore, "交流群"), _fs(22, 0, 22))) {
                if let url = URL(string: "https://github.com/zhpigh/flx/discussions") { NSWorkspace.shared.open(url) }
            },
            palette.t("·", _fs(22, 0, 23)),
            _flxPlainBtn(palette.t(V1Copy.t(localeStore, "邮件"), _fs(22, 0, 22))) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString("feedback@flx.dev", forType: .string)
                viewModel.showToast(V1Copy.t(localeStore, "已复制邮箱：feedback@flx.dev"), tone: .info, logToRuntime: false)
            }
        ])
    }

    private func pasteScreenshotFromClipboard() {
        guard screenshots.count < 4 else { return }
        let pb = NSPasteboard.general
        if pb.data(forType: .png) != nil || pb.data(forType: .tiff) != nil {
            let name = "screenshot-\(screenshots.count + 1).png"
            viewModel.v1State.feedbackScreenshots.append(name)
            viewModel.v1State.notifyChange()
            viewModel.showToast(V1Copy.f(localeStore, "已粘贴图片：{0}", name), tone: .info, logToRuntime: false)
        }
    }

    private func chooseOrPasteScreenshot() {
        guard screenshots.count < 4 else { return }
        let pb = NSPasteboard.general
        if pb.data(forType: .png) != nil || pb.data(forType: .tiff) != nil {
            pasteScreenshotFromClipboard()
            return
        }
        let panel = NSOpenPanel()
        panel.canChooseFiles = true; panel.canChooseDirectories = false; panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.png, .jpeg, .heic, .webP, .image]
        if panel.runModal() == .OK, let url = panel.url {
            viewModel.v1State.feedbackScreenshots.append(url.lastPathComponent)
            viewModel.v1State.notifyChange()
        }
    }

    private func toggleDiagnosticsPreview() {
        withAnimation(.easeInOut(duration: 0.14)) { isPreviewExpanded.toggle() }
        if isPreviewExpanded && !fromCrash {
            let trimmed = _flxTrim(summary)
            if !trimmed.isEmpty {
                flxTask { _ = await viewModel.loadFeedbackPreview(kind: .bug, summary: AppViewModel.sanitizeFeedbackText(trimmed), includeEnv: includeEnv, contactOptional: contact) }
            }
        }
    }

    private func submitFeedback() async {
        let safeSummary = _flxTrim(summary).isEmpty ? "Screenshot feedback (\(screenshots.joined(separator: ", ")))" : summary
        _ = await viewModel.submitFeedbackOneStep(channel: .anonymousRelay, kind: .bug, summary: safeSummary, includeEnv: includeEnv, contactOptional: contact)
        summary = ""; contact = ""; isPreviewExpanded = false
        viewModel.v1State.feedbackScreenshots = []; viewModel.v1State.notifyChange()
        submitted = true
    }
}

/// Modal wrapper for V1 Zero-Tab Feedback modal (launched from bottom sidebar `反馈` or crash banner).
@MainActor @inline(never)
func FeedbackSheetView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    AnyView(FeedbackFormView(viewModel: viewModel, themeController: themeController, localeStore: localeStore, embeddedInSettings: false))
}
