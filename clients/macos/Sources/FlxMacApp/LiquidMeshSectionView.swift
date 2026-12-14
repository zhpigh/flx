// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 8B Native SwiftUI Liquid Mesh inspector panel.
/// - Strict End-State Truth: green indicator ONLY when `endStateTruth == .verified`.
/// - Hosts `OneClickPairSectionView` for transient `flx://pair` QR pairing.
struct LiquidMeshSectionView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            statusHeader
            shareEgressSelector
            dividerLine
            routeProbeSection
            dividerLine
            OneClickPairSectionView(viewModel: viewModel, localeStore: localeStore, palette: palette)
        }
    }

    // MARK: - Trust Circle Status & Share Egress Policy

    private var statusHeader: some View {
        let snap = viewModel.liquidStatus
        let truth = snap?.endStateTruth ?? .unreachable
        return VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 7) {
                Image(systemName: "point.3.connected.trianglepath.dotted")
                    .font(.system(size: 12.5, weight: .regular))
                    .foregroundStyle(palette.accent.swiftUIColor)
                Text(localeStore.ui("liquid.title"))
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Spacer(minLength: 4)
                truthBadge(truth)
            }

            HStack(spacing: 8) {
                Text(
                    localeStore.ui(
                        "liquid.egress_online",
                        params: [
                            "verified": "\(snap?.verifiedEgressCount ?? 0)",
                            "paired": "\(snap?.pairedNodesCount ?? 0)"
                        ]
                    )
                )
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .lineLimit(1)
                Spacer(minLength: 4)
                if let nodeId = snap?.localNodeId, !nodeId.isEmpty {
                    Text(nodeId)
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                        .lineLimit(1)
                        .ltrTechnicalField()
                }
            }
        }
    }

    private var shareEgressSelector: some View {
        let current = viewModel.liquidStatus?.shareEgress ?? .auto
        return HStack(spacing: 8) {
            Text(localeStore.ui("liquid.share.label"))
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .lineLimit(1)
            Spacer(minLength: 4)
            HStack(spacing: 2) {
                ForEach(ShareEgressPolicy.allCases) { policy in
                    let isSelected = current == policy
                    Button {
                        Task { await viewModel.setShareEgressPolicy(policy) }
                    } label: {
                        Text(localeStore.ui(policy.copyKey))
                            .font(.system(size: 11, weight: isSelected ? .semibold : .regular))
                            .foregroundStyle(
                                isSelected
                                    ? palette.accentContrast.swiftUIColor
                                    : palette.textSecondary.swiftUIColor
                            )
                            .padding(.horizontal, 9)
                            .frame(height: 24)
                            .background(
                                RoundedRectangle(cornerRadius: 5)
                                    .fill(isSelected ? palette.accent.swiftUIColor : .clear)
                            )
                    }
                    .buttonStyle(.plain)
                    .disabled(viewModel.isUpdatingLiquidPolicy)
                }
            }
            .padding(2)
            .background(
                RoundedRectangle(cornerRadius: 7)
                    .fill(palette.bgSubtle.swiftUIColor)
            )
        }
    }

    // MARK: - Per-Destination Route Probe

    private var routeProbeSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(spacing: 6) {
                Text(localeStore.ui("liquid.probe.title"))
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Spacer()
                qosPickerRow
            }

            HStack(spacing: 7) {
                Group {
                    if isStaticSnapshot {
                        Text(
                            viewModel.liquidTargetInput.isEmpty
                                ? localeStore.ui("liquid.probe.placeholder")
                                : viewModel.liquidTargetInput
                        )
                        .frame(maxWidth: .infinity, alignment: .leading)
                    } else {
                        TextField(
                            localeStore.ui("liquid.probe.placeholder"),
                            text: $viewModel.liquidTargetInput
                        )
                        .textFieldStyle(.plain)
                        .onSubmit {
                            Task { await viewModel.probeLiquidRoute() }
                        }
                    }
                }
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .padding(.horizontal, 9)
                .frame(height: 29)
                .background(
                    RoundedRectangle(cornerRadius: 6)
                        .fill(palette.bgSubtle.swiftUIColor)
                )
                .ltrTechnicalField()

                Button {
                    Task { await viewModel.probeLiquidRoute() }
                } label: {
                    Text(localeStore.ui(viewModel.isProbingLiquid ? "liquid.probe.running" : "liquid.probe.action"))
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(palette.accentContrast.swiftUIColor)
                        .padding(.horizontal, 10)
                        .frame(height: 29)
                        .background(
                            RoundedRectangle(cornerRadius: 6)
                                .fill(palette.accent.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .disabled(viewModel.isProbingLiquid)
            }

            if let err = viewModel.liquidError {
                Text(err)
                    .font(.system(size: 11))
                    .foregroundStyle(palette.statusDanger.swiftUIColor)
                    .lineLimit(2)
            }

            if let decision = viewModel.lastLiquidDecision {
                decisionCard(decision)
            } else {
                Text(localeStore.ui("liquid.probe.empty"))
                    .font(.system(size: 11))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .lineSpacing(1.5)
            }
        }
    }

    private var qosPickerRow: some View {
        HStack(spacing: 3) {
            ForEach(QosClass.quickPicks) { qos in
                let active = viewModel.liquidQosClass == qos
                Button {
                    viewModel.liquidQosClass = qos
                } label: {
                    Text(qos.shortLabel)
                        .font(.system(size: 10, weight: active ? .semibold : .regular, design: .monospaced))
                        .foregroundStyle(
                            active
                                ? palette.accent.swiftUIColor
                                : palette.textMuted.swiftUIColor
                        )
                        .padding(.horizontal, 5)
                        .padding(.vertical, 2)
                        .background(
                            RoundedRectangle(cornerRadius: 4)
                                .fill(active ? palette.accentSubtle.swiftUIColor : palette.bgSubtle.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .ltrTechnicalField()
            }
        }
    }

    private func decisionCard(_ d: LiquidRouteDecision) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Text(localeStore.ui(d.selectedKind.copyKey))
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                    .lineLimit(1)
                Text(localeStore.ui("liquid.hops_label", params: ["count": "\(d.hops.count)"]))
                    .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .background(RoundedRectangle(cornerRadius: 4).fill(palette.bgSubtle.swiftUIColor))
                    .ltrTechnicalField()
                Spacer(minLength: 4)
                truthBadge(d.endStateTruth)
            }

            if !d.hops.isEmpty {
                Text(d.hops.joined(separator: " -> "))
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .ltrTechnicalField()
            }

            HStack(spacing: 10) {
                metricCell(label: localeStore.ui("liquid.metric.rtt"), value: "\(d.estimatedRttMs) ms")
                metricCell(label: localeStore.ui("liquid.metric.jitter"), value: "\(d.estimatedJitterMs) ms")
                metricCell(label: localeStore.ui("liquid.metric.throughput"), value: formatThroughput(d.estimatedThroughputKbps))
            }

            HStack(spacing: 5) {
                Text(localeStore.ui("liquid.reason"))
                    .font(.system(size: 10.5))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                Text(d.reasonCode)
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .ltrTechnicalField()
            }
        }
        .padding(9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(palette.bgRaised.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
        )
    }

    private func metricCell(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(label)
                .font(.system(size: 9.5))
                .foregroundStyle(palette.textMuted.swiftUIColor)
            Text(value)
                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .ltrTechnicalField()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    // MARK: - Helpers

    private func truthBadge(_ truth: EgressTruth) -> some View {
        let color: Color = {
            switch truth {
            case .verified:
                return palette.statusSuccess.swiftUIColor
            case .degraded:
                return palette.statusAmber.swiftUIColor
            case .unreachable:
                return palette.statusDanger.swiftUIColor
            }
        }()
        return HStack(spacing: 4) {
            Circle()
                .fill(color)
                .frame(width: 6, height: 6)
            Text(localeStore.ui(truth.copyKey))
                .font(.system(size: 10.5, weight: .semibold))
                .foregroundStyle(color)
                .lineLimit(1)
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 2.5)
        .background(
            Capsule().fill(color.opacity(0.14))
        )
    }

    private var dividerLine: some View {
        Rectangle()
            .fill(palette.borderHairline.swiftUIColor)
            .frame(height: 1)
    }

    private func formatThroughput(_ kbps: UInt32) -> String {
        if kbps == 0 { return "--" }
        if kbps >= 1000 {
            return String(format: "%.1f Mbps", Double(kbps) / 1000.0)
        }
        return "\(kbps) kbps"
    }
}
