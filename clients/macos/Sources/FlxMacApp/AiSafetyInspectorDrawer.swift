// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Right `协作与安全` inspector panel for `AiGovernanceView`.
struct AiSafetyInspectorDrawer: View {
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onToggleClose: () -> Void
    let onEmergencyTakeover: () -> Void
    @State private var isToggleHovered: Bool = false
    @State private var isEmergencyHovered: Bool = false

    var body: AnyView {
        let p = palette
        return flxVList(alignment: .leading, spacing: 0, [
            flxHList(alignment: .top, spacing: 8, [
                flxVList(alignment: .leading, spacing: 4, [
                    flxText(localeStore.ui("ai.safety_title"), 13.5, .semibold, p.textPrimary),
                    flxText(localeStore.ui("ai.safety_subtitle"), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)
                ]),
                flxSpacer(8),
                _flxPlainBtn(flxIcon("sidebar.right", 13, .regular, isToggleHovered ? p.textPrimary : p.textSecondary).flxFrame(width: 26, height: 26).craftBg(isToggleHovered ? p.rowHoverFill : .clear, radius: 6), action: onToggleClose)
                    .flxHelp(localeStore.ui("inspector.toggle_help")).flxHover { isToggleHovered = $0 }
            ]).flxPad(.top, 16).flxPad(.horizontal, 16).flxPad(.bottom, 14),
            flxDivider(p.hairline),
            flxScroll(.vertical, indicators: false, flxVList(alignment: .leading, spacing: 10, [
                guardrailCard("checkmark.shield", "ai.guard_pin", "ai.guard_pin_desc"),
                guardrailCard("clock.badge.checkmark", "ai.guard_ttl", "ai.guard_ttl_desc"),
                guardrailCard("bolt.shield", "ai.guard_preempt", "ai.guard_preempt_desc")
            ]).flxPad(16)).flxClip(),
            flxSpacer(8),
            _flxPlainBtn(flxHList(spacing: 6, [
                flxIcon("hand.raised.fill", 11.5, .regular, p.statusRed),
                flxText(localeStore.ui("ai.emergency_takeover"), 12, .medium, p.statusRed).flxLineLimit(1)
            ]).flxFlexFrame(maxWidth: .infinity).flxFrame(height: 34)
            .craftBoxSurface(fill: p.statusRed.opacity(isEmergencyHovered ? 0.14 : 0.08), border: p.statusRed.opacity(0.42), radius: 8, lineWidth: 0.5)
            .flxShapeRR(8), action: onEmergencyTakeover)
            .flxHover { isEmergencyHovered = $0 }.flxPad(.horizontal, 16).flxPad(.bottom, 16)
        ])
    }

    @inline(never)
    private func guardrailCard(_ symbol: String, _ titleKey: String, _ descKey: String) -> AnyView {
        flxHList(alignment: .top, spacing: 10, [
            flxZList([flxRR(7).fill(palette.badgeFill).flxFrame(width: 26, height: 26), flxIcon(symbol, 12, .medium, palette.accent)]),
            flxVList(alignment: .leading, spacing: 3, [
                flxText(localeStore.ui(titleKey), 12, .semibold, palette.textPrimary),
                flxText(localeStore.ui(descKey), 11, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
            ])
        ]).flxPad(12).flxFlexFrame(maxWidth: .infinity, alignment: .leading).craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}
