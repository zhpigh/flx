// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Right-stage Card 2 of `DevicesView`: Free-Flow Optimal Path status & target probe.
@MainActor @inline(never)
func DevicesPathProbeCard(viewModel: AppViewModel, selectedPeer: MeshPeerRecord?, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    let verified = viewModel.liquidStatus?.endStateTruth.isVerified ?? false
    func kindLabel(_ kind: LiquidRouteKind) -> String {
        switch kind {
        case .localDirect, .pinnedBypass: return localeStore.ui("mesh.kind_direct")
        case .peerSingleHopEgress: return localeStore.ui("mesh.kind_peer")
        case .peerMultiHopCascade: return localeStore.ui("mesh.kind_cascade")
        case .upstreamProxy: return localeStore.ui("mesh.kind_upstream")
        case .unreachable: return localeStore.ui("mesh.kind_unreachable")
        }
    }
    let summary: String
    if let d = viewModel.lastLiquidDecision {
        summary = d.estimatedRttMs > 0 ? "\(kindLabel(d.selectedKind)) · \(d.estimatedRttMs) ms" : kindLabel(d.selectedKind)
    } else if let peer = selectedPeer, let rtt = peer.lastRttMs, rtt > 0, peer.linkTruth.isVerified {
        summary = "\(localeStore.ui(peer.linkTruth == .directVerified ? "mesh.kind_direct" : "mesh.kind_peer")) · \(rtt) ms"
    } else { summary = localeStore.ui("mesh.kind_direct") }

    var rows: [AnyView] = [
        flxHList(spacing: 8, [
            flxText(localeStore.ui("mesh.route_title"), 13.5, .semibold, palette.textPrimary), flxSpacer(),
            flxHList(spacing: 6, [CraftStatusDot(color: verified ? palette.statusGreen : palette.textTertiary, size: 6), flxText(summary, 12, .medium, palette.textSecondary)])
        ]),
        flxHList(spacing: 8, [
            TextField(localeStore.ui("mesh.route_placeholder"), text: Binding(get: { viewModel.liquidProbeTarget }, set: { viewModel.liquidProbeTarget = $0 }))
                .flxPlainTextField().flxSetFont(flxFont(12, .regular, .monospaced)).flxFg(palette.textPrimary)
                .flxPad(.horizontal, 10).flxFrame(height: 30)
                .craftBoxSurface(fill: palette.inputFill, border: palette.cardBorder, radius: 7).ltrTechnicalField(),
            CraftBorderedButton(title: localeStore.ui(viewModel.isResolvingLiquidRoute ? "mesh.route_probing" : "mesh.route_probe_btn"), systemImage: "point.topleft.down.to.point.bottomright.curvepath", palette: palette, disabled: viewModel.isResolvingLiquidRoute) {
                flxTask { await viewModel.resolveLiquidRoute() }
            }
        ])
    ]
    if let d = viewModel.lastLiquidDecision {
        rows.append(flxDivider(palette.hairline))
            let probeDisplay: NodeLatencyDisplay = d.estimatedRttMs > 0 ? .measured(UInt64(d.estimatedRttMs)) : .untested
            rows.append(flxHList(spacing: 10, [
                CraftStatusDot(color: d.endStateTruth.isVerified ? palette.statusGreen : palette.statusAmber, size: 6),
                flxText(d.target, 12, .medium, palette.textPrimary).ltrTechnicalField(),
                flxText("·", 12, .regular, palette.textTertiary),
                flxText(kindLabel(d.selectedKind), 12, .regular, palette.textSecondary),
                flxSpacer(),
                flxNumericText(latencyText(for: probeDisplay, localeStore: localeStore), 12, .medium, craftLatencyColor(for: probeDisplay, palette: palette)).ltrTechnicalField()
            ]))
    }
    return flxVList(alignment: .leading, spacing: 12, rows).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)
}
