// SPDX-License-Identifier: Apache-2.0

import Foundation
#if canImport(SwiftUI)
import SwiftUI
#endif

/// Strict tvOS 10-foot visual tokens matching `design/tokens/tokens.json`:
/// - 0px hairlines; pure tonal surface hierarchy `#111316 -> #1C1F26 -> #272B35`.
/// - 3px Stardust Blue (`#58A6FF`) focus ring.
/// - 5% overscan safe margin (54pt vertical, 96pt horizontal).
/// - Body >= 24pt, heading 38pt, zero emoji.
public enum FlxTvDesignTokens {
    public static let bgCanvasHex = "#111316"
    public static let bgElevatedHex = "#1C1F26"
    public static let bgRaisedHex = "#272B35"
    public static let textPrimaryHex = "#F2F4F8"
    public static let textSecondaryHex = "#8C93A1"
    public static let accentHex = "#58A6FF"
    public static let accentContrastHex = "#0C1118"

    public static let overscanVerticalPt: CGFloat = 54
    public static let overscanHorizontalPt: CGFloat = 96
    public static let focusRingWidthPt: CGFloat = 3
    public static let bodyFontPt: CGFloat = 24
    public static let headingFontPt: CGFloat = 38
    public static let hairlineBorderWidthPt: CGFloat = 0
}

#if canImport(SwiftUI)
private func tvColor(_ hex: UInt32) -> Color {
    Color(
        .sRGB,
        red: Double((hex >> 16) & 0xFF) / 255.0,
        green: Double((hex >> 8) & 0xFF) / 255.0,
        blue: Double(hex & 0xFF) / 255.0,
        opacity: 1.0
    )
}

public struct FlxTvHomeView: View {
    @State private var connected = false
    @State private var mode = "rule"
    @State private var exitIso = "JP"
    @State private var exitCity = "Tokyo"
    @State private var rttMs = 36
    @State private var pairingCode = "482915"
    @FocusState private var focusedElement: String?

    public init() {}

    public var body: some View {
        VStack(alignment: .leading, spacing: 32) {
            // Top Stage: ISO capsule + Exit title + telemetry (zero hairlines)
            HStack(alignment: .center, spacing: 20) {
                Text(exitIso)
                    .font(.system(size: FlxTvDesignTokens.bodyFontPt, weight: .semibold, design: .monospaced))
                    .foregroundColor(tvColor(0xF2F4F8))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(tvColor(0x1C1F26))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                Text(exitCity)
                    .font(.system(size: FlxTvDesignTokens.headingFontPt, weight: .semibold))
                    .foregroundColor(tvColor(0xF2F4F8))
                Spacer()
                Text(connected ? "\(rttMs) ms  VLESS" : "Disconnected")
                    .font(.system(size: FlxTvDesignTokens.bodyFontPt, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(tvColor(0x8C93A1))
            }

            // Primary Power CTA with 3px accent focus ring
            Button {
                connected.toggle()
            } label: {
                Text(connected ? "Disconnect Tunnel" : "Connect Tunnel")
                    .font(.system(size: 28, weight: .semibold))
                    .foregroundColor(tvColor(0x0C1118))
                    .frame(maxWidth: .infinity, minHeight: 76)
                    .background(tvColor(0x58A6FF))
                    .clipShape(RoundedRectangle(cornerRadius: 16))
                    .overlay(
                        RoundedRectangle(cornerRadius: 16)
                            .stroke(
                                tvColor(0x58A6FF),
                                lineWidth: focusedElement == "power" ? FlxTvDesignTokens.focusRingWidthPt : 0
                            )
                            .padding(-4)
                    )
            }
            .buttonStyle(.plain)
            .focused($focusedElement, equals: "power")

            // Routing Mode Selector (tonal surface elevation only, 0px hairlines)
            HStack(spacing: 28) {
                ForEach(["rule", "global", "direct"], id: \.self) { item in
                    let isSelected = mode == item
                    let isFocused = focusedElement == item
                    Button {
                        mode = item
                    } label: {
                        Text(item.capitalized)
                            .font(.system(size: FlxTvDesignTokens.bodyFontPt, weight: .medium))
                            .foregroundColor(tvColor(0xF2F4F8))
                            .frame(maxWidth: .infinity, minHeight: 72)
                            .background(isSelected || isFocused ? tvColor(0x272B35) : tvColor(0x1C1F26))
                            .clipShape(RoundedRectangle(cornerRadius: 14))
                            .overlay(
                                RoundedRectangle(cornerRadius: 14)
                                    .stroke(
                                        tvColor(0x58A6FF),
                                        lineWidth: isFocused ? FlxTvDesignTokens.focusRingWidthPt : 0
                                    )
                                    .padding(-4)
                            )
                    }
                    .buttonStyle(.plain)
                    .focused($focusedElement, equals: item)
                }
            }

            // LAN Push Zero-Remote-Typing Pairing Surface (#1C1F26 elevated plane)
            HStack {
                VStack(alignment: .leading, spacing: 8) {
                    Text("LAN Push Ready (_flx-push._tcp)")
                        .font(.system(size: FlxTvDesignTokens.bodyFontPt, weight: .medium))
                        .foregroundColor(tvColor(0xF2F4F8))
                    Text("Send subscription from flx on iOS, Android, or Desktop")
                        .font(.system(size: 20))
                        .foregroundColor(tvColor(0x8C93A1))
                }
                Spacer()
                Text(pairingCode)
                    .font(.system(size: 36, weight: .semibold, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(tvColor(0x58A6FF))
                    .padding(.horizontal, 24)
                    .padding(.vertical, 14)
                    .background(tvColor(0x272B35))
                    .clipShape(RoundedRectangle(cornerRadius: 12))
            }
            .padding(28)
            .background(tvColor(0x1C1F26))
            .clipShape(RoundedRectangle(cornerRadius: 16))
        }
        .padding(.vertical, FlxTvDesignTokens.overscanVerticalPt)
        .padding(.horizontal, FlxTvDesignTokens.overscanHorizontalPt)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(tvColor(0x111316).ignoresSafeArea())
    }
}
#endif
