// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Wave 83B on-demand single-layer monochrome summary strip for active L1 multiplexed tunnels.
/// Strictly renders ONLY when `snapshot.activeTunnels > 0` (zero noise when idle or unsupported).
@MainActor @inline(never)
func LiveConnTunnelSummaryStrip(
    snapshot: L1ObservabilitySnapshot?,
    palette p: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView? {
    guard let snapshot,
          snapshot.shouldDisplaySummaryStrip,
          let text = snapshot.formattedSummaryLine(localeStore: localeStore) else {
        return nil
    }
    return flxHList(alignment: .center, spacing: 8, [
        flxIcon("point.3.connected.trianglepath.dotted", 11.5, .medium, p.textSecondary),
        flxNumericText(text, 11.5, .medium, p.textPrimary)
            .flxLineLimit(1, trunc: .tail)
            .ltrTechnicalField(),
        flxSpacer(4)
    ])
    .flxPad(flxEdge(12, 7))
    .craftBoxSurface(fill: p.cardSecondary, border: p.hairline, radius: 8, lineWidth: 0.5)
}
