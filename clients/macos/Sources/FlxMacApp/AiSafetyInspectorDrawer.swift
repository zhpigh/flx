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
                    Text(localeStore.ui("ai.safety_title"))
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(palette.textPrimary)
                    Text(localeStore.ui("ai.safety_subtitle"))
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }

                Spacer(minLength: 8)

                Button(action: onToggleClose) {
                    Image(systemName: "sidebar.right")
                        .font(.system(size: 13, weight: .regular))
                        .foregroundStyle(isToggleHovered ? palette.textPrimary : palette.textSecondary)
                        .frame(width: 26, height: 26)
                        .background(
                            isToggleHovered ? palette.rowHoverFill : .clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .help(localeStore.ui("inspector.toggle_help"))
                .onHover { isToggleHovered = $0 }
            }
            .padding(.top, 16)
            .padding(.horizontal, 16)
            .padding(.bottom, 14)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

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
                        .font(.system(size: 11.5))
                    Text(localeStore.ui("ai.emergency_takeover"))
                        .font(.system(size: 12, weight: .medium))
                        .lineLimit(1)
                }
                .foregroundStyle(palette.statusRed)
                .frame(maxWidth: .infinity)
                .frame(height: 34)
                .background(
                    palette.statusRed.opacity(isEmergencyHovered ? 0.14 : 0.08),
                    in: RoundedRectangle(cornerRadius: 8, style: .continuous)
                )
                .overlay {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.statusRed.opacity(0.42), lineWidth: 0.5)
                }
                .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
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
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(palette.badgeFill)
                    .frame(width: 26, height: 26)
                Image(systemName: symbol)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(palette.accent)
            }

            VStack(alignment: .leading, spacing: 3) {
                Text(title)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)
                Text(desc)
                    .font(.system(size: 11))
                    .foregroundStyle(palette.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .craftElevatedCard(palette: palette, cornerRadius: 10)
    }
}
