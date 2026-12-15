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

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 4) {
                    flxText(localeStore.ui("ai.safety_title"), 13.5, .semibold, palette.textPrimary)
                    flxText(localeStore.ui("ai.safety_subtitle"), 11.5, .regular, palette.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                Spacer(minLength: 8)

                Button(action: onToggleClose) {
                    flxIcon("sidebar.right", 13, .regular, isToggleHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .craftBg(isToggleHovered ? palette.rowHoverFill : .clear, radius: 6)
                }
                .buttonStyle(.plain)
                .help(localeStore.ui("inspector.toggle_help"))
                .onHover { isToggleHovered = $0 }
            }
            .padding(.top, 16)
            .padding(.horizontal, 16)
            .padding(.bottom, 14)

            flxDivider(palette.hairline)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 10) {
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
                .padding(16)
            }
            .clipped()

            Spacer(minLength: 8)

            Button(action: onEmergencyTakeover) {
                HStack(spacing: 6) {
                    Image(systemName: "hand.raised.fill")
                        .font(flxFont(11.5))
                    Text(localeStore.ui("ai.emergency_takeover"))
                        .font(flxFont(12, .medium))
                        .lineLimit(1)
                }
                .foregroundColor(palette.statusRed)
                .frame(maxWidth: .infinity)
                .frame(height: 34)
                .craftBoxSurface(fill: palette.statusRed.opacity(isEmergencyHovered ? 0.14 : 0.08), border: palette.statusRed.opacity(0.42), radius: 8, lineWidth: 0.5)
                .contentShape(flxRR(8))
            }
            .buttonStyle(.plain)
            .onHover { isEmergencyHovered = $0 }
            .padding(.horizontal, 16)
            .padding(.bottom, 16)
        }
    }

    private func guardrailCard(symbol: String, title: String, desc: String) -> some View {
        HStack(alignment: .top, spacing: 10) {
            ZStack {
                flxRR(7)
                    .fill(palette.badgeFill)
                    .frame(width: 26, height: 26)
                flxIcon(symbol, 12, .medium, palette.accent)
            }

            VStack(alignment: .leading, spacing: 3) {
                flxText(title, 12, .semibold, palette.textPrimary)
                flxText(desc, 11, .regular, palette.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}
