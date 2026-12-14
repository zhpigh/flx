// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 2: My Devices
/// Pure Apple-native macOS `Form.formStyle(.grouped)`:
/// - Section 1: Native switch (`Toggle.toggleStyle(.switch)`) + native section `footer`
/// - Section 2: Paired devices list or macOS 14 `ContentUnavailableView`
/// - Native unified toolbar button opening real `.sheet` (`PairDeviceSheetView`)
struct DevicesView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore

    private var shareBinding: Binding<Bool> {
        Binding(
            get: { (viewModel.liquidStatus?.shareEgress ?? .auto) != .off },
            set: { next in
                Task { await viewModel.setShareEgressPolicy(next ? .auto : .off) }
            }
        )
    }

    var body: some View {
        Form {
            Section {
                Toggle(localeStore.ui("devices.share_toggle"), isOn: shareBinding)
                    .toggleStyle(.switch)
                    .disabled(viewModel.isUpdatingLiquidPolicy)
            } footer: {
                Text(localeStore.ui("devices.share_hint"))
                    .frame(maxWidth: .infinity, alignment: .leading)
            }

            Section(localeStore.ui("devices.paired_section")) {
                if viewModel.meshPeers.isEmpty {
                    ContentUnavailableView {
                        Label(localeStore.ui("devices.empty_title"), systemImage: "laptopcomputer.and.iphone")
                    } description: {
                        Text(localeStore.ui("devices.empty_hint"))
                    } actions: {
                        Button(localeStore.ui("devices.pair_btn"), action: openPairSheet)
                            .buttonStyle(.borderedProminent)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 24)
                } else {
                    ForEach(viewModel.meshPeers) { peer in
                        deviceRow(peer)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(localeStore.ui("devices.title"))
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(action: openPairSheet) {
                    Label(localeStore.ui("devices.pair_btn"), systemImage: "qrcode")
                }
            }
        }
    }

    private func openPairSheet() {
        viewModel.isPairSheetPresented = true
        Task { await viewModel.createPairingCode() }
    }

    private func deviceRow(_ peer: MeshPeerRecord) -> some View {
        HStack(spacing: 12) {
            Image(systemName: deviceSymbol(for: peer.identity.hostname))
                .font(.title3)
                .foregroundStyle(.secondary)
                .frame(width: 24)

            VStack(alignment: .leading, spacing: 2) {
                Text(peer.identity.hostname)
                    .font(.body.weight(.medium))
                    .lineLimit(1)

                HStack(spacing: 5) {
                    Circle()
                        .fill(peerStatusColor(peer.linkTruth))
                        .frame(width: 7, height: 7)
                    Text(peerStatusLabel(peer.linkTruth))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            Spacer(minLength: 8)

            if let rtt = peer.lastRttMs {
                let display = NodeLatencyDisplay.measured(UInt64(rtt))
                Text("\(rtt) ms")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(nativeLatencyColor(for: display))
                    .ltrTechnicalField()
            } else {
                Text("—")
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 2)
    }

    private func deviceSymbol(for hostname: String) -> String {
        let lower = hostname.lowercased()
        if lower.contains("iphone") || lower.contains("phone") {
            return "iphone"
        }
        if lower.contains("ipad") || lower.contains("tablet") {
            return "ipad"
        }
        if lower.contains("studio") || lower.contains("imac") || lower.contains("desktop") {
            return "desktopcomputer"
        }
        if lower.contains("router") {
            return "wifi.router"
        }
        return "laptopcomputer"
    }

    private func peerStatusColor(_ truth: MeshLinkTruth) -> Color {
        if truth.isVerified {
            return .green
        }
        if truth == .connecting || truth == .pendingVerify || truth == .degraded {
            return .orange
        }
        return Color(nsColor: .tertiaryLabelColor)
    }

    private func peerStatusLabel(_ truth: MeshLinkTruth) -> String {
        if truth.isVerified {
            return localeStore.ui("devices.online")
        }
        if truth == .offline {
            return localeStore.ui("devices.offline")
        }
        return localeStore.ui("devices.connecting")
    }
}
