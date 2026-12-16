// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Right `协作与安全` inspector panel for `AiGovernanceView` matching `mgo`'s AI console:
/// 3 plain-language kernel guardrails + bottom red-bordered emergency takeover button.
struct AiSafetyInspectorDrawer: View {
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    let onToggleClose: () -> Void
    let onEmergencyTakeover: () -> Void

    @State private var isToggleHovered: Bool = false
    @State private var isEmergencyHovered: Bool = false

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 0) {
            FlxHStack(alignment: .top) {
                FlxVStack(alignment: .leading, spacing: 4) {
                    flxText(localeStore.ui("ai.safety_title"), 13.5, .semibold, palette.textPrimary)
                    flxText(localeStore.ui("ai.safety_subtitle"), 11.5, .regular, palette.textSecondary)
                        .flxFixed(horizontal: false, vertical: true)
                }

                Spacer(minLength: 8)

                FlxBtn(action: onToggleClose) {
                    flxIcon("sidebar.right", 13, .regular, isToggleHovered ? palette.textPrimary : palette.textSecondary)
                        .flxFrame(width: 26, height: 26)
                        .craftBg(isToggleHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .flxHelp(localeStore.ui("inspector.toggle_help"))
                .flxHover { isToggleHovered = $0 }
            }
            .flxPad(.top, 16)
            .flxPad(.horizontal, 16)
            .flxPad(.bottom, 14)

            flxDivider(palette.hairline)

            FlxScroll(.vertical, showsIndicators: false) {
                FlxVStack(alignment: .leading, spacing: 10) {
                    guardrailCard(
                        symbol: "checkmark.shield",
                        title: localeStore.ui("ai.guard_pin"),
                        desc: localeStore.ui("ai.guard_pin_desc")
                    )
                    guardrailCard(
                        symbol: "clock.badge.checkmark",
                        title: localeStore.ui("ai.guard_ttl"),
                        desc: localeStore.ui("ai.guard_ttl_desc")
                    )
                    guardrailCard(
                        symbol: "bolt.shield",
                        title: localeStore.ui("ai.guard_preempt"),
                        desc: localeStore.ui("ai.guard_preempt_desc")
                    )
                }
                .flxPad(16)
            }
            .flxClip()

            Spacer(minLength: 8)

            FlxBtn(action: onEmergencyTakeover) {
                FlxHStack(spacing: 6) {
                    Image(systemName: "hand.raised.fill")
                        .flxSetFont(flxFont(11.5))
                    Text(localeStore.ui("ai.emergency_takeover"))
                        .flxSetFont(flxFont(12, .medium))
                        .flxLineLimit(1)
                }
                .flxFg(palette.statusRed)
                .flxFlexFrame(maxWidth: .infinity)
                .flxFrame(height: 34)
                .craftBoxSurface(fill: palette.statusRed.opacity(isEmergencyHovered ? 0.14 : 0.08), border: palette.statusRed.opacity(0.42), radius: 8, lineWidth: 0.5)
                .flxShapeRR(8)
            }
            .flxHover { isEmergencyHovered = $0 }
            .flxPad(.horizontal, 16)
            .flxPad(.bottom, 16)
        }
    }

    private func guardrailCard(symbol: String, title: String, desc: String) -> some View {
        FlxHStack(alignment: .top, spacing: 10) {
            FlxZStack {
                flxRR(7)
                    .fill(palette.badgeFill)
                    .flxFrame(width: 26, height: 26)
                flxIcon(symbol, 12, .medium, palette.accent)
            }

            FlxVStack(alignment: .leading, spacing: 3) {
                flxText(title, 12, .semibold, palette.textPrimary)
                flxText(desc, 11, .regular, palette.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            }
        }
        .flxPad(12)
        .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}
