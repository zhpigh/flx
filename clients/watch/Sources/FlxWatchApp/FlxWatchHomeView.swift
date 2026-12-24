// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxWatchCore
#if canImport(SwiftUI)
import SwiftUI

private func watchColor(_ hex: UInt32) -> Color {
    Color(
        .sRGB,
        red: Double((hex >> 16) & 0xFF) / 255.0,
        green: Double((hex >> 8) & 0xFF) / 255.0,
        blue: Double(hex & 0xFF) / 255.0,
        opacity: 1.0
    )
}

/// Minimalist watchOS SwiftUI companion screen (OLED pure black `#000000`):
/// - Top dial status pill (Connected/Disconnected + ISO + RTT)
/// - 1-tap Tunnel Toggle
/// - Pure 2-mode switch (`Rule | Global`)
/// - Pinned `Auto Select (Fastest)` + quick exit list
/// - First-time Mesh pairing wrist approval card (`Approve` / `Reject`)
/// - Subscription sovereignty wrist decision (`Nodes Only` / `Full` / `Reject`).
public struct FlxWatchHomeView: View {
    @ObservedObject private var viewModel: FlxWatchViewModel

    public init(viewModel: FlxWatchViewModel = FlxWatchViewModel()) {
        self.viewModel = viewModel
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                dialStatusHeader

                if let pairReq = viewModel.pendingPairApproval {
                    wristPairApprovalCard(pairReq)
                }

                if let shareReq = viewModel.pendingSharePrompt {
                    wristSubShareCard(shareReq)
                }

                // 1-click Tunnel Power Toggle
                Button {
                    viewModel.toggleTunnel()
                } label: {
                    Text(viewModel.connected ? "Disconnect" : "Connect")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(watchColor(0x0C1118))
                        .frame(maxWidth: .infinity, minHeight: 40)
                        .background(viewModel.connected ? watchColor(0x3FB950) : watchColor(0x58A6FF))
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                }
                .buttonStyle(.plain)

                // Pure 2-Mode Switch: Rule | Global
                HStack(spacing: 6) {
                    ForEach(FlxWatchRoutingMode.uiModes) { item in
                        Button {
                            viewModel.switchMode(item)
                        } label: {
                            Text(item == .rule ? "Rule" : "Global")
                                .font(.system(size: 13, weight: .medium))
                                .foregroundColor(viewModel.mode == item ? watchColor(0xF2F4F8) : watchColor(0x8C93A1))
                                .frame(maxWidth: .infinity, minHeight: 36)
                                .background(viewModel.mode == item ? watchColor(0x1E2430) : watchColor(0x12151B))
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                        }
                        .buttonStyle(.plain)
                    }
                }

                // Exit Quick Picker (Auto Select pinned first)
                VStack(alignment: .leading, spacing: 6) {
                    Text("Default Exit")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundColor(watchColor(0x8C93A1))
                    ForEach(viewModel.routableExitOptions) { option in
                        Button {
                            viewModel.selectExit(option.id)
                        } label: {
                            HStack {
                                Text(option.regionIso)
                                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                                    .foregroundColor(watchColor(0x58A6FF))
                                Text(option.label)
                                    .font(.system(size: 12))
                                    .foregroundColor(watchColor(0xF2F4F8))
                                    .lineLimit(1)
                                Spacer()
                                if viewModel.selectedOutbound == option.id {
                                    Image(systemName: "checkmark")
                                        .font(.system(size: 11, weight: .bold))
                                        .foregroundColor(watchColor(0x3FB950))
                                }
                            }
                            .padding(.horizontal, 8)
                            .frame(minHeight: 34)
                            .background(watchColor(0x12151B))
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .padding(8)
        }
        .background(watchColor(0x000000))
    }

    private var dialStatusHeader: some View {
        let snap = viewModel.dialSnapshot
        return HStack(spacing: 6) {
            Circle()
                .fill(snap.connected ? watchColor(0x3FB950) : watchColor(0x8C93A1))
                .frame(width: 8, height: 8)
            Text(snap.connected ? "\(snap.exitIso) · \(snap.rttMs.map { "\($0)ms" } ?? "--")" : "Offline")
                .font(.system(size: 13, weight: .semibold, design: .monospaced))
                .foregroundColor(watchColor(0xF2F4F8))
            Spacer()
            Text(snap.mode == .rule ? "RULE" : "GLOBAL")
                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                .foregroundColor(watchColor(0x58A6FF))
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(watchColor(0x090B0E))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func wristPairApprovalCard(_ req: FlxWatchPairApprovalRequest) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Mesh Pair Request")
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(watchColor(0xF59E0B))
            Text("\(req.peerDisplayName) · \(req.shortCode)")
                .font(.system(size: 12))
                .foregroundColor(watchColor(0xF2F4F8))
            HStack(spacing: 6) {
                Button("Approve") { viewModel.respondToPairApproval(approve: true) }
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(watchColor(0x0C1118))
                    .frame(maxWidth: .infinity, minHeight: 34)
                    .background(watchColor(0x3FB950))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                    .buttonStyle(.plain)

                Button("Reject") { viewModel.respondToPairApproval(approve: false) }
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundColor(watchColor(0xF2F4F8))
                    .frame(maxWidth: .infinity, minHeight: 34)
                    .background(watchColor(0xE5484D))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                    .buttonStyle(.plain)
            }
        }
        .padding(8)
        .background(watchColor(0x141820))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }

    private func wristSubShareCard(_ req: FlxWatchSubSharePrompt) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Sub Share · \(req.peerDisplayName)")
                .font(.system(size: 12, weight: .semibold))
                .foregroundColor(watchColor(0x58A6FF))
            Text("\(req.group) (\(req.nodeCount) nodes)")
                .font(.system(size: 11))
                .foregroundColor(watchColor(0x8C93A1))
            HStack(spacing: 4) {
                Button("Nodes") { viewModel.respondToSubShare(decision: .nodesOnly) }
                Button("Full") { viewModel.respondToSubShare(decision: .full) }
                Button("Reject") { viewModel.respondToSubShare(decision: .reject) }
            }
            .font(.system(size: 11, weight: .medium))
        }
        .padding(8)
        .background(watchColor(0x141820))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}
#endif
