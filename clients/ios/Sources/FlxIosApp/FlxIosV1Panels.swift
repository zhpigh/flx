// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Zero-Tab Feedback Modal (no category tabs; textarea + up to 4 screenshots + optional contact + diagnostics preview).
public struct FlxIosZeroTabFeedbackModal: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var wave3031Store: FlxIosWave3031Store
    private let knownHosts: [String]
    private let palette: FlxIosPalette
    @State private var submitted = false

    public init(
        v1Store: FlxIosV1Store,
        wave3031Store: FlxIosWave3031Store,
        knownHosts: [String],
        palette: FlxIosPalette
    ) {
        self.v1Store = v1Store
        self.wave3031Store = wave3031Store
        self.knownHosts = knownHosts
        self.palette = palette
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Feedback")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                if submitted {
                    Text("Thank you. Your feedback has been recorded.")
                        .font(.system(size: 13))
                        .foregroundColor(palette.statusSuccess.color)
                } else {
                    TextEditor(text: $v1Store.feedbackDraft.text)
                        .font(.system(size: FlxMobileMetrics.minInputFontPt))
                        .frame(minHeight: 110)
                        .padding(8)
                        .background(palette.bgInput.color)
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(palette.borderHairline.color, lineWidth: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale)))
                        .clipShape(RoundedRectangle(cornerRadius: 8))

                    VStack(alignment: .leading, spacing: 8) {
                        Button("Add Screenshot (\(v1Store.feedbackDraft.attachments.count)/4)") {
                            v1Store.feedbackDraft.addAttachment("shot-\(v1Store.feedbackDraft.attachments.count + 1).png")
                        }
                        .disabled(v1Store.feedbackDraft.attachments.count >= FlxZeroTabFeedbackDraft.maxAttachments)
                        .font(.system(size: 12, weight: .medium))
                        .frame(maxWidth: .infinity, minHeight: 38)
                        .background(palette.bgElevated.color)
                        .clipShape(RoundedRectangle(cornerRadius: 8))

                        TextField("Contact (optional)", text: $v1Store.feedbackDraft.contact)
                            .font(.system(size: 14))
                            .padding(9)
                            .frame(maxWidth: .infinity)
                            .background(palette.bgInput.color)
                            .overlay(RoundedRectangle(cornerRadius: 8).stroke(palette.borderHairline.color, lineWidth: FlxMobileMetrics.hairlinePt))
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                    }

                    Toggle("Include basic diagnostics (redacted)", isOn: $v1Store.feedbackDraft.includeDiagnostics)
                        .font(.system(size: 13))
                        .foregroundColor(palette.textPrimary.color)

                    if v1Store.feedbackDraft.includeDiagnostics {
                        Button(v1Store.feedbackDraft.previewDiagnostics ? "Hide Diagnostics" : "Preview Diagnostics") {
                            v1Store.feedbackDraft.previewDiagnostics.toggle()
                        }
                        .font(.system(size: 12))
                        .foregroundColor(palette.textSecondary.color)
                        if v1Store.feedbackDraft.previewDiagnostics {
                            Text("Version: v1.0.0 · OS: iOS/iPadOS · Privacy: Redacted")
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundColor(palette.textSecondary.color)
                                .padding(8)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(palette.bgExpand.color)
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                        }
                    }

                    Button("Send Feedback") {
                        wave3031Store.feedbackSummary = v1Store.feedbackDraft.text
                        _ = wave3031Store.generateFeedbackPreview(knownHosts: knownHosts)
                        wave3031Store.feedbackUserConsented = true
                        _ = wave3031Store.submitFeedback(channel: .anonymousRelay)
                        submitted = true
                    }
                    .disabled(!v1Store.feedbackDraft.canSubmit)
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.accent.color)
                    .foregroundColor(palette.accentContrast.color)
                    .clipShape(RoundedRectangle(cornerRadius: 9))

                    VStack(alignment: .leading, spacing: 4) {
                        Text("GitHub: zhpigh/flx · Telegram")
                        Text("Email: feedback@flx.dev")
                    }
                    .font(.system(size: 11.5))
                    .foregroundColor(palette.textMuted.color)
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }
}

public struct FlxIosRuleDbSheet: View {
    @ObservedObject private var v1Store: FlxIosV1Store
    @ObservedObject private var viewModel: FlxIosViewModel
    private let palette: FlxIosPalette
    @State private var draftName = ""
    @State private var draftUrl = ""
    @State private var testDomain = ""

    public init(v1Store: FlxIosV1Store, viewModel: FlxIosViewModel, palette: FlxIosPalette) {
        self.v1Store = v1Store
        self.viewModel = viewModel
        self.palette = palette
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Rule DB & Remote Rule-Sets")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                TextField("GeoSite/GeoIP Source URL", text: $v1Store.ruleDb.geoSourceUrl)
                    .font(.system(size: 14, design: .monospaced))
                    .padding(10)
                    .background(palette.bgInput.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                TextField("Rule-Set Name", text: $draftName)
                    .font(.system(size: 14))
                    .padding(10)
                    .background(palette.bgInput.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                TextField("https://example.com/rules.mrs", text: $draftUrl)
                    .font(.system(size: 14, design: .monospaced))
                    .padding(10)
                    .background(palette.bgInput.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                Button("Add Remote Rule-Set") {
                    v1Store.addRemoteRuleSet(name: draftName, url: draftUrl)
                    draftName = ""
                    draftUrl = ""
                }
                .frame(maxWidth: .infinity, minHeight: 40)
                .background(palette.accent.color)
                .foregroundColor(palette.accentContrast.color)
                .clipShape(RoundedRectangle(cornerRadius: 8))

                ForEach(v1Store.ruleDb.remoteRuleSets) { rs in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(rs.name).font(.system(size: 13, weight: .medium))
                            Text(rs.url).font(.system(size: 11, design: .monospaced)).foregroundColor(palette.textSecondary.color)
                        }
                        Spacer()
                        Button("Remove") { v1Store.removeRemoteRuleSet(id: rs.id) }
                            .font(.system(size: 12))
                            .foregroundColor(palette.statusDanger.color)
                    }
                }

                TextField("Instant Domain Match Preview (rules.test)", text: $testDomain)
                    .font(.system(size: 14, design: .monospaced))
                    .padding(10)
                    .background(palette.bgInput.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                Button("Preview Match") { _ = viewModel.evaluateRuleLocally(target: testDomain) }
                    .font(.system(size: 13, weight: .medium))
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }
}

public struct FlxIosMeshSelfSettingsSheet: View {
    @ObservedObject private var v1Store: FlxIosV1Store
    private let palette: FlxIosPalette

    public init(v1Store: FlxIosV1Store, palette: FlxIosPalette) {
        self.v1Store = v1Store
        self.palette = palette
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Self Device Settings")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                TextField("Device Name", text: $v1Store.meshSelf.deviceName)
                    .font(.system(size: 15))
                    .padding(10)
                    .background(palette.bgInput.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                Toggle("Stealth Mode (shields_up: block inbound peer initiation)", isOn: $v1Store.meshSelf.shieldsUp)
                Toggle("Allow Exit Node (share internet with paired peers)", isOn: $v1Store.meshSelf.allowExitNode)
                Toggle("Share Local Subnet Routes", isOn: $v1Store.meshSelf.subnetSharingEnabled)
                TextField("Custom Relay URL (optional)", text: $v1Store.meshSelf.customRelayUrl)
                    .font(.system(size: 13, design: .monospaced))
                    .padding(10)
                    .background(palette.bgInput.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color)
    }
}
#endif
