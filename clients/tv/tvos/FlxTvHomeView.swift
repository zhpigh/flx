// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxTvModels
#if canImport(SwiftUI)
import SwiftUI
#endif

/// Strict tvOS 10-foot visual tokens matching `design/tokens/tokens.json`:
/// - 0px hairlines; pure tonal surface hierarchy `#111316 -> #1C1F26 -> #272B35`.
/// - 3px Stardust Blue (`#58A6FF`) focus ring.
/// - 5% overscan safe margin (54pt vertical, 96pt horizontal).
/// - Body >= 24pt, heading 38pt, zero emoji, zero bare trash icons.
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

/// Minimalist 10-foot Apple TV (tvOS) control stage aligned with Wave 18B:
/// - 1-click Tunnel Toggle
/// - Pure 2-mode switch (`Rule | Global`)
/// - Pinned `Auto Select (Fastest)` + Borrow Egress from Mesh peers
/// - Large-screen Permanent Pairing QR + Short Code (`pair.regenerate`, zero server config)
/// - Remote D-pad action sheet menu (zero bare trash icons).
public struct FlxTvHomeView: View {
    @ObservedObject private var viewModel: FlxTvViewModel
    @FocusState private var focusedElement: String?
    @State private var showRemoteMenu: Bool = false

    public init(viewModel: FlxTvViewModel = FlxTvViewModel()) {
        self.viewModel = viewModel
    }

    public var body: some View {
        let fastest = viewModel.fastestNode
        let exitIso = fastest?.regionIso ?? "AUTO"
        let exitTitle = viewModel.selectedOutbound == FlxTvViewModel.autoFastestOutbound
            ? "Auto Select · \(fastest?.name ?? "Fastest")"
            : viewModel.selectedOutbound

        VStack(alignment: .leading, spacing: 28) {
            // Top Stage: Brand mark + ISO capsule + Exit title + telemetry (zero hairlines)
            HStack(alignment: .center, spacing: 20) {
                FlxTvBrandMark(size: 44)
                Text(exitIso)
                    .font(.system(size: FlxTvDesignTokens.bodyFontPt, weight: .semibold, design: .monospaced))
                    .foregroundColor(tvColor(0xF2F4F8))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(tvColor(0x1C1F26))
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                Text(exitTitle)
                    .font(.system(size: FlxTvDesignTokens.headingFontPt, weight: .semibold))
                    .foregroundColor(tvColor(0xF2F4F8))
                    .lineLimit(1)
                Spacer()
                Text(viewModel.connected ? "\(fastest?.lastRttMs ?? 26) ms  \(fastest?.proto ?? "VLESS")" : "Disconnected")
                    .font(.system(size: FlxTvDesignTokens.bodyFontPt, design: .monospaced))
                    .monospacedDigit()
                    .foregroundColor(tvColor(0x8C93A1))
            }

            // Primary Power CTA with 3px accent focus ring
            Button {
                viewModel.connected.toggle()
            } label: {
                Text(viewModel.connected ? "Disconnect Tunnel" : "Connect Tunnel")
                    .font(.system(size: 28, weight: .semibold))
                    .foregroundColor(tvColor(0x0C1118))
                    .frame(maxWidth: .infinity, minHeight: 76)
                    .background(tvColor(0x58A6FF))
                    .clipShape(RoundedRectangle(cornerRadius: 16))
                    .overlay(
                        RoundedRectangle(cornerRadius: 16)
                            .stroke(tvColor(0x58A6FF), lineWidth: focusedElement == "power" ? FlxTvDesignTokens.focusRingWidthPt : 0)
                            .padding(-4)
                    )
            }
            .buttonStyle(.plain)
            .focused($focusedElement, equals: "power")

            // Pure 2-Mode Selector: Rule | Global (tonal surface elevation only, 0px hairlines)
            HStack(spacing: 28) {
                ForEach(FlxTvRoutingMode.uiModes) { item in
                    let isSelected = viewModel.mode == item
                    let isFocused = focusedElement == item.rawValue
                    Button {
                        viewModel.switchMode(item)
                    } label: {
                        Text(item == .rule ? "Rule" : "Global")
                            .font(.system(size: FlxTvDesignTokens.bodyFontPt, weight: .medium))
                            .foregroundColor(tvColor(0xF2F4F8))
                            .frame(maxWidth: .infinity, minHeight: 72)
                            .background(isSelected || isFocused ? tvColor(0x272B35) : tvColor(0x1C1F26))
                            .clipShape(RoundedRectangle(cornerRadius: 14))
                            .overlay(
                                RoundedRectangle(cornerRadius: 14)
                                    .stroke(tvColor(0x58A6FF), lineWidth: isFocused ? FlxTvDesignTokens.focusRingWidthPt : 0)
                                    .padding(-4)
                            )
                    }
                    .buttonStyle(.plain)
                    .focused($focusedElement, equals: item.rawValue)
                }
            }

            // Quick Big-Screen Actions: Auto Select + Borrow Mesh Egress + D-Pad Remote Menu
            HStack(spacing: 24) {
                Button {
                    viewModel.selectAutoFastest()
                } label: {
                    Text("Auto Select (Fastest)")
                        .font(.system(size: 22, weight: .medium))
                        .foregroundColor(tvColor(0xF2F4F8))
                        .frame(maxWidth: .infinity, minHeight: 64)
                        .background(focusedElement == "auto" ? tvColor(0x272B35) : tvColor(0x1C1F26))
                        .clipShape(RoundedRectangle(cornerRadius: 14))
                }
                .buttonStyle(.plain)
                .focused($focusedElement, equals: "auto")

                if let peer = viewModel.peers.first {
                    Button {
                        viewModel.borrowPeerEgress(peerId: peer.id)
                    } label: {
                        Text("Borrow Egress: \(peer.displayName)")
                            .font(.system(size: 22, weight: .medium))
                            .foregroundColor(tvColor(0xF2F4F8))
                            .frame(maxWidth: .infinity, minHeight: 64)
                            .background(focusedElement == "borrow" ? tvColor(0x272B35) : tvColor(0x1C1F26))
                            .clipShape(RoundedRectangle(cornerRadius: 14))
                    }
                    .buttonStyle(.plain)
                    .focused($focusedElement, equals: "borrow")
                }

                Button {
                    showRemoteMenu = true
                } label: {
                    Text("Remote Menu")
                        .font(.system(size: 22, weight: .medium))
                        .foregroundColor(tvColor(0xF2F4F8))
                        .frame(minWidth: 200, minHeight: 64)
                        .background(focusedElement == "menu" ? tvColor(0x272B35) : tvColor(0x1C1F26))
                        .clipShape(RoundedRectangle(cornerRadius: 14))
                }
                .buttonStyle(.plain)
                .focused($focusedElement, equals: "menu")
            }

            // Permanent Large-Screen Pairing & LAN Push Surface (Zero Server Config)
            HStack {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Permanent Mesh Pairing · _flx-push._tcp")
                        .font(.system(size: FlxTvDesignTokens.bodyFontPt, weight: .medium))
                        .foregroundColor(tvColor(0xF2F4F8))
                    Text("Scan QR or enter short code · Never expires · Summary-only subscription sync")
                        .font(.system(size: 20))
                        .foregroundColor(tvColor(0x8C93A1))
                }
                Spacer()
                Button {
                    viewModel.regeneratePermanentPair()
                } label: {
                    Text(viewModel.pairCode.shortCode)
                        .font(.system(size: 36, weight: .semibold, design: .monospaced))
                        .monospacedDigit()
                        .foregroundColor(tvColor(0x58A6FF))
                        .padding(.horizontal, 24)
                        .padding(.vertical, 14)
                        .background(tvColor(0x272B35))
                        .clipShape(RoundedRectangle(cornerRadius: 12))
                }
                .buttonStyle(.plain)
                .focused($focusedElement, equals: "pair")
            }
            .padding(28)
            .background(tvColor(0x1C1F26))
            .clipShape(RoundedRectangle(cornerRadius: 16))
        }
        .padding(.vertical, FlxTvDesignTokens.overscanVerticalPt)
        .padding(.horizontal, FlxTvDesignTokens.overscanHorizontalPt)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(tvColor(0x111316).ignoresSafeArea())
        .confirmationDialog("Remote Actions", isPresented: $showRemoteMenu) {
            Button("Regenerate Permanent Pair Code") { viewModel.regeneratePermanentPair() }
            if let peer = viewModel.peers.first {
                if peer.state == .connected {
                    Button("Disconnect \(peer.displayName) (Keep Record)") { viewModel.disconnectPeerKeepRecord(peerId: peer.id) }
                } else {
                    Button("Reconnect \(peer.displayName)") { viewModel.reconnectPeer(peerId: peer.id) }
                    Button("Forget \(peer.displayName)", role: .destructive) { viewModel.forgetPeer(peerId: peer.id) }
                }
            }
            Button("Retest LAN Discovery") { viewModel.lanRetestHealthy = true }
        }
    }
}
#endif
