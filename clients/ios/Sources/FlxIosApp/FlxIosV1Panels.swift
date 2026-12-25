// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Zero-Tab Feedback Modal (localized, 4 screenshots, diagnostics redaction preview, clickable channels & checkmark done view).
public struct FlxIosZeroTabFeedbackModal: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let knownHosts: [String]
    private let palette: FlxIosPalette
    private let onToast: (String) -> Void
    @State private var submitted = false

    @MainActor public init(
        v1Store: FlxIosV1Store,
        wave3031Store: FlxIosWave3031Store,
        localeStore: FlxIosLocaleStore? = nil,
        knownHosts: [String],
        palette: FlxIosPalette,
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.v1Store = v1Store
        self.wave3031Store = wave3031Store
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.knownHosts = knownHosts
        self.palette = palette
        self.onToast = onToast
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text(localeStore.t("反馈与建议", en: "Feedback & Suggestions"))
                    .font(.system(size: 18, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                if submitted {
                    VStack(spacing: 12) {
                        Image(systemName: "checkmark.circle")
                            .font(.system(size: 36, weight: .light)).foregroundColor(palette.statusSuccess.color)
                        Text(localeStore.t("感谢你的反馈", en: "Thank you for your feedback"))
                            .font(.system(size: 15, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                        Button(localeStore.t("好的", en: "Done")) { submitted = false; dismiss() }
                            .frame(maxWidth: .infinity, minHeight: 42)
                            .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 9))
                            .foregroundColor(palette.accentContrast.color)
                            .buttonStyle(FlxIosPressFeedbackStyle())
                    }
                    .frame(maxWidth: .infinity).padding(20)
                    .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 12))
                } else {
                    TextEditor(text: $v1Store.feedbackDraft.text)
                        .font(.system(size: FlxMobileMetrics.minInputFontPt))
                        .frame(minHeight: 110).padding(8)
                        .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.borderHairline.color, lineWidth: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale)))

                    Button(action: { v1Store.feedbackDraft.addAttachment("photo-\(v1Store.feedbackDraft.attachments.count + 1).png") }) {
                        HStack(spacing: 6) {
                            Image(systemName: "photo.on.rectangle").font(.system(size: 13))
                            Text("\(localeStore.t("添加截图", en: "Add Screenshot")) (\(v1Store.feedbackDraft.attachments.count)/4)").font(.system(size: 12.5, weight: .medium))
                        }
                        .frame(maxWidth: .infinity, minHeight: 38)
                        .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                        .foregroundColor(palette.textPrimary.color)
                    }
                    .disabled(v1Store.feedbackDraft.attachments.count >= FlxZeroTabFeedbackDraft.maxAttachments)
                    .buttonStyle(FlxIosPressFeedbackStyle())

                    TextField(localeStore.t("联系方式（选填）", en: "Contact (optional)"), text: $v1Store.feedbackDraft.contact)
                        .font(.system(size: 14)).padding(9)
                        .background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))

                    Toggle(localeStore.t("附带脱敏诊断信息", en: "Include basic diagnostics (redacted)"), isOn: $v1Store.feedbackDraft.includeDiagnostics)
                        .font(.system(size: 13)).foregroundColor(palette.textPrimary.color)

                    if v1Store.feedbackDraft.includeDiagnostics {
                        Button(v1Store.feedbackDraft.previewDiagnostics ? localeStore.t("隐藏诊断预览", en: "Hide Diagnostics") : localeStore.t("预览脱敏信息", en: "Preview Diagnostics")) {
                            v1Store.feedbackDraft.previewDiagnostics.toggle()
                        }
                        .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
                        if v1Store.feedbackDraft.previewDiagnostics {
                            Text("Version: v1.0.0 · OS: iOS/iPadOS · Privacy: Redacted")
                                .font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                                .padding(8).frame(maxWidth: .infinity, alignment: .leading)
                                .background(palette.bgExpand.color, in: RoundedRectangle(cornerRadius: 6))
                        }
                    }

                    Button(localeStore.t("提交反馈", en: "Send Feedback")) {
                        wave3031Store.feedbackSummary = v1Store.feedbackDraft.text
                        _ = wave3031Store.generateFeedbackPreview(knownHosts: knownHosts)
                        wave3031Store.feedbackUserConsented = true
                        _ = wave3031Store.submitFeedback(channel: .anonymousRelay)
                        v1Store.recordAudit(action: "feedback.submit", detail: "diag=\(v1Store.feedbackDraft.includeDiagnostics)")
                        submitted = true
                    }
                    .disabled(!v1Store.feedbackDraft.canSubmit)
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 9))
                    .foregroundColor(palette.accentContrast.color)
                    .buttonStyle(FlxIosPressFeedbackStyle())

                    HStack(spacing: 8) {
                        channelPill("GitHub") { onToast("https://github.com/zhpigh/flx/issues") }
                        channelPill("Telegram") { onToast("https://t.me/flx_community") }
                        channelPill("feedback@flx.dev") { onToast(localeStore.t("已复制邮箱", en: "Copied email")) }
                    }
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }

    private func channelPill(_ title: String, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .font(.system(size: 11.5, weight: .medium))
            .padding(.horizontal, 10).frame(height: 30)
            .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 7))
            .foregroundColor(palette.textSecondary.color)
            .buttonStyle(FlxIosPressFeedbackStyle())
    }
}

/// Complete Rule DB & Remote Rule-Sets modal (built-in version badge + Update Now + Auto-Update seg + Reset Default URL + Remote CRUD).
public struct FlxIosRuleDbSheet: View {
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var viewModel: FlxIosViewModel
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    private let onToast: (String) -> Void
    @State private var draftName = ""
    @State private var draftUrl = ""

    @MainActor public init(
        v1Store: FlxIosV1Store,
        viewModel: FlxIosViewModel,
        localeStore: FlxIosLocaleStore? = nil,
        palette: FlxIosPalette,
        onToast: @escaping (String) -> Void = { _ in }
    ) {
        self.v1Store = v1Store
        self.viewModel = viewModel
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.palette = palette
        self.onToast = onToast
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text(localeStore.t("规则库与远程规则集", en: "Rule DB & Remote Rule-Sets"))
                        .font(.system(size: 17, weight: .semibold)).foregroundColor(palette.textPrimary.color)
                    Spacer()
                    Text(v1Store.ruleDb.geoVersion).font(.system(size: 11, design: .monospaced))
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(palette.bgSubtle.color, in: Capsule())
                }
                HStack(spacing: 6) {
                    ForEach([("daily", localeStore.t("每天", en: "Daily")), ("weekly", localeStore.t("每周", en: "Weekly")), ("manual", localeStore.t("手动", en: "Manual"))], id: \.0) { code, lbl in
                        Button(lbl) { v1Store.ruleDb.geoAutoUpdate = code }
                            .frame(maxWidth: .infinity, minHeight: 34)
                            .background(v1Store.ruleDb.geoAutoUpdate == code ? palette.bgSegActive.color : palette.bgTrack.color, in: RoundedRectangle(cornerRadius: 7))
                            .foregroundColor(palette.textPrimary.color)
                    }
                }
                HStack(spacing: 8) {
                    TextField("GeoSite/GeoIP URL", text: $v1Store.ruleDb.geoSourceUrl)
                        .font(.system(size: 13, design: .monospaced)).padding(9).background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                    Button(localeStore.t("恢复默认", en: "Reset")) { v1Store.ruleDb.geoSourceUrl = "https://rules.flx.dev/geosite-geoip.dat" }
                        .font(.system(size: 12)).foregroundColor(palette.textSecondary.color)
                }
                Button(localeStore.t("立即更新规则库", en: "Update Rule DB Now")) {
                    _ = FlxIosRpcBuilder.rulesetRefresh(id: nil)
                    onToast(localeStore.t("内置规则库已是最新", en: "Rule DB is up to date"))
                }
                .frame(maxWidth: .infinity, minHeight: 38)
                .background(palette.bgElevated.color, in: RoundedRectangle(cornerRadius: 8))
                .foregroundColor(palette.textPrimary.color)

                Divider()
                TextField(localeStore.t("远程规则集名称", en: "Rule-Set Name"), text: $draftName)
                    .font(.system(size: 14)).padding(10).background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                TextField("https://example.com/rules.mrs", text: $draftUrl)
                    .font(.system(size: 14, design: .monospaced)).padding(10).background(palette.bgInput.color, in: RoundedRectangle(cornerRadius: 8))
                Button(localeStore.t("添加远程规则集", en: "Add Remote Rule-Set")) {
                    v1Store.addRemoteRuleSet(name: draftName, url: draftUrl)
                    draftName = ""; draftUrl = ""
                }
                .frame(maxWidth: .infinity, minHeight: 40)
                .background(palette.accent.color, in: RoundedRectangle(cornerRadius: 8))
                .foregroundColor(palette.accentContrast.color)

                ForEach(v1Store.ruleDb.remoteRuleSets) { rs in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(rs.name).font(.system(size: 13, weight: .medium))
                            Text(rs.url).font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                        }
                        Spacer()
                        Button(localeStore.t("刷新", en: "Refresh")) { _ = FlxIosRpcBuilder.rulesetRefresh(id: rs.id); onToast(localeStore.t("已刷新", en: "Refreshed")) }
                            .font(.system(size: 12))
                        Button(localeStore.t("删除", en: "Remove")) { v1Store.removeRemoteRuleSet(id: rs.id) }
                            .font(.system(size: 12)).foregroundColor(palette.statusDanger.color)
                    }
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }
}

public struct FlxIosMeshSelfSettingsSheet: View {
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette

    @MainActor public init(v1Store: FlxIosV1Store, localeStore: FlxIosLocaleStore? = nil, palette: FlxIosPalette) {
        self.v1Store = v1Store
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.palette = palette
    }

    public var body: some View {
        FlxIosDeviceEditSheet(
            deviceId: "self",
            viewModel: FlxIosViewModel(),
            v1Store: v1Store,
            wave3031Store: FlxIosWave3031Store(),
            localeStore: localeStore,
            palette: palette,
            onToast: { _ in }
        )
    }
}
#endif
