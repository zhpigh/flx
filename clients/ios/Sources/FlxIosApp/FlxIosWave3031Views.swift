// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Progressive-disclosure Active Exits capsule shown only when groups or shared circles are active.
public struct FlxIosActiveExitsCapsule: View {
    private let summary: FlxActiveExitSummary
    private let palette: FlxIosPalette

    public init(summary: FlxActiveExitSummary, palette: FlxIosPalette) {
        self.summary = summary
        self.palette = palette
    }

    public var body: some View {
        if summary.capsuleVisible {
            HStack(spacing: 10) {
                Text("Active Exits")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                Spacer()
                Text("Groups \(summary.activeGroupCount) · Circles \(summary.borrowedCircleCount)")
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundColor(palette.textSecondary.color)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(palette.bgSubtle.color)
            .clipShape(RoundedRectangle(cornerRadius: 10))
        }
    }
}

/// Multi-circle hard-isolation section with single-circle auto-hide, per-circle VPN Share toggle,
/// and collapsible Advanced new-circle creation.
public struct FlxIosCircleSectionView: View {
    @ObservedObject private var store: FlxIosWave3031Store
    private let palette: FlxIosPalette

    @State private var showNewCircle = false
    @State private var newCircleName = ""

    public init(store: FlxIosWave3031Store, palette: FlxIosPalette) {
        self.store = store
        self.palette = palette
    }

    public var body: some View {
        let active = store.selectedCircle
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Mesh Circle")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                Spacer()
                Text("\(active.subnetCidr) · \(active.dnsSuffix)")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundColor(palette.textSecondary.color)
            }

            // Progressive disclosure: hide circle switcher when only 1 circle exists
            if store.shouldShowCircleSwitcher {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(store.circles) { circle in
                            let selected = circle.circleId == active.circleId
                            Button(circle.displayName) {
                                store.selectedCircleId = circle.circleId
                            }
                            .font(.system(size: 13, weight: .medium))
                            .padding(.horizontal, 12)
                            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                            .background(selected ? palette.accent.color : palette.bgRaised.color)
                            .foregroundColor(selected ? palette.accentContrast.color : palette.textPrimary.color)
                            .clipShape(Capsule())
                        }
                    }
                }
            }

            HStack {
                Text("VPN Share (\(active.displayName))")
                    .font(.system(size: 13))
                    .foregroundColor(palette.textSecondary.color)
                Spacer()
                Menu {
                    ForEach(FlxVpnShareMode.allCases) { mode in
                        Button(mode.rawValue) {
                            store.setCircleVpnShare(circleId: active.circleId, mode: mode)
                        }
                    }
                } label: {
                    Text(active.vpnShareMode.rawValue)
                        .font(.system(size: 12, weight: .medium, design: .monospaced))
                        .padding(.horizontal, 10)
                        .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                        .background(palette.bgRaised.color)
                        .foregroundColor(palette.textPrimary.color)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                }
            }

            DisclosureGroup("Advanced: New Isolated Circle", isExpanded: $showNewCircle) {
                VStack(spacing: 8) {
                    TextField("Circle name (e.g. Family, Studio)", text: $newCircleName)
                        .font(.system(size: FlxMobileMetrics.minInputFontPt))
                        .padding(10)
                        .background(palette.bgRaised.color)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                    Button("Create Isolated Circle") {
                        store.createCircle(displayName: newCircleName)
                        newCircleName = ""
                        showNewCircle = false
                    }
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.accent.color)
                    .foregroundColor(palette.accentContrast.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }
                .padding(.top, 6)
            }
            .font(.system(size: 13))
            .foregroundColor(palette.textSecondary.color)
        }
        .padding(14)
        .background(palette.bgSubtle.color)
        .clipShape(RoundedRectangle(cornerRadius: 12))
    }
}

/// Custom outbound groups view: multi-select node pool + StrictHold toggle (zero bare trash icons).
public struct FlxIosOutboundGroupsView: View {
    @ObservedObject private var store: FlxIosWave3031Store
    private let nodes: [FlxOutboundNode]
    private let palette: FlxIosPalette

    @State private var showBuilder = false
    @State private var draftName = ""
    @State private var draftNodes: Set<String> = []
    @State private var draftStrictHold = true

    public init(store: FlxIosWave3031Store, nodes: [FlxOutboundNode], palette: FlxIosPalette) {
        self.store = store
        self.nodes = nodes
        self.palette = palette
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(store.outboundGroups) { group in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(group.name) (\(group.nodeIds.count))")
                            .font(.system(size: 14, weight: .medium))
                            .foregroundColor(palette.textPrimary.color)
                        Text("\(group.strategy.rawValue) · \(group.outagePolicy.rawValue)")
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundColor(palette.textSecondary.color)
                    }
                    Spacer()
                    Button(group.isStrictHold ? "HOLD" : "FALL") {
                        store.toggleGroupStrictHold(groupId: group.groupId)
                    }
                    .font(.system(size: 12, design: .monospaced))
                    Button(group.enabled ? "ON" : "OFF") {
                        store.toggleGroupEnabled(groupId: group.groupId)
                    }
                    .font(.system(size: 12, weight: .semibold))
                }
                .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                    Button("Remove", role: .destructive) {
                        store.deleteGroup(groupId: group.groupId)
                    }
                }
            }

            DisclosureGroup("New Custom Outbound Group", isExpanded: $showBuilder) {
                VStack(alignment: .leading, spacing: 8) {
                    TextField("Group name (e.g. AI Pool)", text: $draftName)
                        .font(.system(size: FlxMobileMetrics.minInputFontPt))
                        .padding(10)
                        .background(palette.bgSubtle.color)
                        .clipShape(RoundedRectangle(cornerRadius: 8))

                    ForEach(nodes.filter { !$0.isInfoPlaceholder }) { node in
                        let picked = draftNodes.contains(node.name)
                        Button {
                            if picked { draftNodes.remove(node.name) } else { draftNodes.insert(node.name) }
                        } label: {
                            HStack {
                                Text(picked ? "[x] \(node.name)" : "[ ] \(node.name)")
                                    .font(.system(size: 13))
                                    .foregroundColor(palette.textPrimary.color)
                                Spacer()
                                Text(node.regionIso)
                                    .font(.system(size: 11, design: .monospaced))
                                    .foregroundColor(palette.textSecondary.color)
                            }
                            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                        }
                    }

                    Toggle("StrictHold (Fail-closed if pool offline)", isOn: $draftStrictHold)
                        .font(.system(size: 13))

                    Button("Save Group") {
                        guard !draftNodes.isEmpty else { return }
                        store.upsertGroup(
                            name: draftName,
                            nodeIds: Array(draftNodes).sorted(),
                            strategy: .fastest,
                            outagePolicy: draftStrictHold ? .strictHold : .fallbackDefault
                        )
                        draftName = ""
                        draftNodes.removeAll()
                        showBuilder = false
                    }
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.accent.color)
                    .foregroundColor(palette.accentContrast.color)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }
                .padding(.top, 6)
            }
            .font(.system(size: 13))
            .foregroundColor(palette.textSecondary.color)
        }
    }
}

/// Strategy B monochrome 3-route sovereign feedback sheet (mandatory sanitized preview + explicit consent).
public struct FlxIosFeedbackSheetView: View {
    @ObservedObject private var store: FlxIosWave3031Store
    private let knownHosts: [String]
    private let palette: FlxIosPalette

    public init(store: FlxIosWave3031Store, knownHosts: [String], palette: FlxIosPalette) {
        self.store = store
        self.knownHosts = knownHosts
        self.palette = palette
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text("Sovereign Feedback")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundColor(palette.textPrimary.color)
                Text("Zero silent reporting. Mandatory local redaction preview & explicit confirmation.")
                    .font(.system(size: 12))
                    .foregroundColor(palette.textSecondary.color)

                HStack(spacing: 8) {
                    ForEach(FlxFeedbackKind.userSelectable) { kind in
                        let sel = store.feedbackKind == kind
                        Button(kind.rawValue.uppercased()) {
                            store.feedbackKind = kind
                            store.feedbackPreview = nil
                            store.feedbackUserConsented = false
                        }
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .padding(.horizontal, 12)
                        .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
                        .background(sel ? palette.accent.color : palette.bgSubtle.color)
                        .foregroundColor(sel ? palette.accentContrast.color : palette.textSecondary.color)
                        .clipShape(Capsule())
                    }
                }

                TextField("Describe the issue or request", text: $store.feedbackSummary)
                    .font(.system(size: FlxMobileMetrics.minInputFontPt))
                    .padding(10)
                    .background(palette.bgSubtle.color)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .onChange(of: store.feedbackSummary) { _, _ in
                        store.feedbackPreview = nil
                        store.feedbackUserConsented = false
                    }

                Button("Generate Sanitized Preview") {
                    store.generateFeedbackPreview(knownHosts: knownHosts)
                }
                .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                .background(palette.bgRaised.color)
                .foregroundColor(palette.textPrimary.color)
                .clipShape(RoundedRectangle(cornerRadius: 10))

                if let preview = store.feedbackPreview {
                    Text("VERIFIED · REDACTIONS: \(preview.redaction.totalRedactions) · \(preview.relayBytes) B")
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundColor(palette.textPrimary.color)
                    Text(preview.jsonPlaintext)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundColor(palette.textSecondary.color)
                        .padding(10)
                        .background(palette.bgSubtle.color)
                        .clipShape(RoundedRectangle(cornerRadius: 8))

                    Toggle("I reviewed the sanitized preview and consent to submit", isOn: $store.feedbackUserConsented)
                        .font(.system(size: 13))

                    let canSubmit = store.feedbackUserConsented && preview.redaction.verified
                    Button("1. Send via Anonymous Relay") {
                        _ = store.submitFeedback(channel: .anonymousRelay)
                    }
                    .disabled(!canSubmit)
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.accent.color)
                    .foregroundColor(palette.accentContrast.color)
                    .clipShape(RoundedRectangle(cornerRadius: 10))

                    Button("2. Open GitHub Issue") {
                        _ = store.submitFeedback(channel: .githubUrl)
                    }
                    .disabled(!canSubmit)
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.bgRaised.color)
                    .foregroundColor(palette.textPrimary.color)
                    .clipShape(RoundedRectangle(cornerRadius: 10))

                    Button("3. Copy Email / Markdown Bundle") {
                        _ = store.submitFeedback(channel: .mailto)
                    }
                    .disabled(!canSubmit)
                    .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                    .background(palette.bgRaised.color)
                    .foregroundColor(palette.textPrimary.color)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                }

                if !store.lastFeedbackStatus.isEmpty {
                    Text(store.lastFeedbackStatus)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundColor(palette.textSecondary.color)
                }
            }
            .padding(FlxMobileMetrics.stagePaddingPt)
        }
        .background(palette.bgCanvas.color.ignoresSafeArea())
    }
}
#endif
