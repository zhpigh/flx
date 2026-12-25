// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Right `协作与安全` inspector panel for `AiGovernanceView`.
@MainActor @inline(never)
func AiSafetyInspectorDrawer(
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onToggleClose: @escaping () -> Void,
    onEmergencyTakeover: @escaping () -> Void
) -> AnyView {
    let p = palette
    func guardrailCard(_ symbol: String, _ titleKey: String, _ descKey: String) -> AnyView {
        flxHList(alignment: .top, spacing: 10, [
            flxZList([flxRR(7).fill(p.badgeFill).flxFrame(width: 26, height: 26), p.ic(symbol, _fs(24, 1, 25))]),
            flxV2(3, p.u(localeStore, titleKey, _fs(24, 2, 21)), p.u(localeStore, descKey, _fs(22, 0, 22, 2)))
        ]).flxPad(12).flxFillWLead().craftElevatedCard(palette: p, cornerRadius: 10)
    }
    let cards = flxScroll(.vertical, indicators: false, flxV3(10, guardrailCard("checkmark.shield", "ai.guard_pin", "ai.guard_pin_desc"), guardrailCard("clock.badge.checkmark", "ai.guard_ttl", "ai.guard_ttl_desc"), guardrailCard("bolt.shield", "ai.guard_preempt", "ai.guard_preempt_desc")).flxPad(16)).flxClip()
    return _flxIntState(0) { st in
        let isToggleHovered = (st.wrappedValue & 1) != 0
        let isEmergencyHovered = (st.wrappedValue & 2) != 0
        return flxV5(0, flxHList(alignment: .top, spacing: 8, [
                flxV2(4, p.u(localeStore, _Uk.ai_safety_title, _fs(27, 2, 21)), p.u(localeStore, _Uk.ai_safety_subtitle, _fs(23, 0, 22, 2))),
                flxSpacer(8),
                _flxPlainBtn(flxIcon("sidebar.right", 13, .regular, isToggleHovered ? p.textPrimary : p.textSecondary).flxFrame(width: 26, height: 26).craftBg(isToggleHovered ? p.rowHoverFill : .clear, radius: 6), action: onToggleClose)
                    .flxHelp(localeStore.ui(_Uk.inspector_toggle_help)).flxHover { _flxSetBit(st, 1, $0) }
            ]).flxPad(.top, 16).flxPadH(16).flxPad(.bottom, 14), p.div(), cards, flxSpacer(8), _flxPlainBtn(flxH2(6, p.ic("hand.raised.fill", _fs(23, 0, 30)), p.u(localeStore, _Uk.ai_emergency_takeover, _fs(24, 1, 30, 1))).flxFlexFrame(maxWidth: .infinity).flxFrame(height: 34)
            .craftBoxSurface(fill: p.statusRed.opacity(isEmergencyHovered ? 0.14 : 0.08), border: p.statusRed.opacity(0.42), radius: 8, lineWidth: 0.5)
            .flxShapeRR(8), action: onEmergencyTakeover)
            .flxHover { _flxSetBit(st, 2, $0) }.flxPadH(16).flxPad(.bottom, 16))
    }
}
#endif
