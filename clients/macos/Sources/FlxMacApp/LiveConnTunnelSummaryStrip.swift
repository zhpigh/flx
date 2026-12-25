// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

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
    return flxH3(8, p.ic("point.3.connected.trianglepath.dotted", _fs(23, 1, 22)), p.n(text, _fs(23, 1, 21))
            .flxLineLimit(1, trunc: .tail)
            .ltrTechnicalField(), flxSpacer(4))
    .flxPad(12, 7)
    .flxBox(p, 4, 6, 8)
}
#endif
