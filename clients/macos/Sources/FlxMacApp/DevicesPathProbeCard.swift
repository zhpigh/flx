// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Right-stage Card 2 of `DevicesView`: Free-Flow Optimal Path status & target probe.
struct DevicesPathProbeCard: View {
    @ObservedObject var viewModel: AppViewModel
    let selectedPeer: MeshPeerRecord?
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: some View {
        let verified = viewModel.liquidStatus?.endStateTruth.isVerified ?? false

        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text(localeStore.ui("mesh.route_title"))
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)

                Spacer()

                HStack(spacing: 6) {
                    CraftStatusDot(
                        color: verified ? palette.statusGreen : palette.textTertiary,
                        size: 6
                    )
                    Text(humanRouteSummary)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.textSecondary)
                }
            }

            HStack(spacing: 8) {
                TextField(
                    localeStore.ui("mesh.route_placeholder"),
                    text: $viewModel.liquidProbeTarget
                )
                .textFieldStyle(.plain)
                .font(.system(size: 12, design: .monospaced))
                .foregroundStyle(palette.textPrimary)
                .padding(.horizontal, 10)
                .frame(height: 30)
                .background(palette.inputFill, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                }
                .ltrTechnicalField()

                CraftBorderedButton(
                    title: localeStore.ui(
                        viewModel.isResolvingLiquidRoute ? "mesh.route_probing" : "mesh.route_probe_btn"
                    ),
                    systemImage: "point.topleft.down.to.point.bottomright.curvepath",
                    palette: palette,
                    disabled: viewModel.isResolvingLiquidRoute
                        || viewModel.liquidProbeTarget.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ) {
                    Task { await viewModel.resolveLiquidRoute() }
                }
            }

            if let decision = viewModel.lastLiquidDecision {
                Rectangle()
                    .fill(palette.hairline)
                    .frame(height: 0.5)

                HStack(spacing: 10) {
                    CraftStatusDot(
                        color: decision.endStateTruth.isVerified ? palette.statusGreen : palette.statusAmber,
                        size: 6
                    )
                    Text(decision.target)
                        .font(.system(size: 12, weight: .medium, design: .monospaced))
                        .foregroundStyle(palette.textPrimary)
                        .ltrTechnicalField()
                    Text("·").foregroundStyle(palette.textTertiary)
                    Text(humanKindLabel(decision.selectedKind))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary)
                    Spacer()
                    Text("\(decision.estimatedRttMs) ms")
                        .font(.system(size: 12, weight: .medium, design: .monospaced))
                        .foregroundStyle(
                            craftLatencyColor(for: .measured(UInt64(decision.estimatedRttMs)), palette: palette)
                        )
                        .ltrTechnicalField()
                }
            }
        }
        .padding(16)
        .craftElevatedCard(palette: palette, cornerRadius: 12)
    }

    private var humanRouteSummary: String {
        if let decision = viewModel.lastLiquidDecision {
            return "\(humanKindLabel(decision.selectedKind)) · \(decision.estimatedRttMs) ms"
        }
        if let peer = selectedPeer, let rtt = peer.lastRttMs, peer.linkTruth.isVerified {
            let kind = peer.linkTruth == .directVerified ? "mesh.kind_direct" : "mesh.kind_peer"
            return "\(localeStore.ui(kind)) · \(rtt) ms"
        }
        return localeStore.ui("mesh.kind_direct")
    }

    private func humanKindLabel(_ kind: LiquidRouteKind) -> String {
        switch kind {
        case .localDirect, .pinnedBypass: return localeStore.ui("mesh.kind_direct")
        case .peerSingleHopEgress: return localeStore.ui("mesh.kind_peer")
        case .peerMultiHopCascade: return localeStore.ui("mesh.kind_cascade")
        case .upstreamProxy: return localeStore.ui("mesh.kind_upstream")
        case .unreachable: return localeStore.ui("mesh.kind_unreachable")
        }
    }
}
