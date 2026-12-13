// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Lower ~25% quiet 1px hairline secondary rows below the primary stage:
/// - Optional pending 2PC confirmation banner
/// - Exit quality summary row (Protocol, Fake-IP, Kill Switch)
/// - AI temporary leases row (Empty-State Subtraction when 0; restrained amber + TTL +
///   isolated proxy port + 1-click Human Preempt when active)
struct SecondaryHairlineRows: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxThemePalette

    var body: some View {
        VStack(spacing: 0) {
            if let pendingTx = viewModel.status?.pendingTx {
                hairlineDivider
                pendingTransactionRow(pendingTx)
            }

            hairlineDivider
            exitQualityRow

            hairlineDivider
            aiLeaseRow
        }
    }

    private var exitQualityRow: some View {
        let proto = viewModel.activeOutboundNode?.protocolName.uppercased() ?? "DIRECT"
        let fakeIpText = (viewModel.status?.fakeIp ?? true)
            ? viewModel.localeStore.ui("bool.on")
            : viewModel.localeStore.ui("bool.off")
        let ksText = (viewModel.status?.killSwitch ?? true)
            ? viewModel.localeStore.ui("bool.on")
            : viewModel.localeStore.ui("bool.off")

        return HStack(spacing: 16) {
            Text(viewModel.localeStore.ui("section.quality"))
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)

            Spacer()

            qualityBadge(label: viewModel.localeStore.ui("quality.protocol"), value: proto, isTechnical: true)
            qualityBadge(label: viewModel.localeStore.ui("quality.fake_ip"), value: fakeIpText, isTechnical: false)
            qualityBadge(label: viewModel.localeStore.ui("quality.kill_switch"), value: ksText, isTechnical: false)
        }
        .padding(.vertical, 14)
    }

    private func qualityBadge(label: String, value: String, isTechnical: Bool) -> some View {
        HStack(spacing: 5) {
            Text(label)
                .font(.system(size: 12))
                .foregroundStyle(palette.textMuted.swiftUIColor)
            Text(value)
                .font(.system(size: 12, weight: .medium, design: isTechnical ? .monospaced : .default))
                .monospacedDigit()
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                .ltrTechnicalField()
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(palette.bgSubtle.swiftUIColor)
        )
    }

    @ViewBuilder
    private var aiLeaseRow: some View {
        let activeCount = viewModel.totalActiveAiGovernanceCount
        if activeCount == 0 {
            // Empty-State Subtraction: collapse cleanly into one quiet 1px hairline row
            HStack(spacing: 12) {
                Text(viewModel.localeStore.ui("section.ai_leases"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                Spacer()
                Text(viewModel.localeStore.ui("lease.none"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textMuted.swiftUIColor)
            }
            .padding(.vertical, 14)
        } else {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Circle()
                        .fill(palette.statusAmber.swiftUIColor)
                        .frame(width: 7, height: 7)
                    Text(viewModel.localeStore.ui("section.ai_leases"))
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)

                    Text(viewModel.localeStore.ui("lease.active_count", params: ["count": "\(activeCount)"]))
                        .font(.system(size: 12, weight: .medium))
                        .monospacedDigit()
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(palette.statusAmberSubtle.swiftUIColor))

                    Spacer()

                    Button {
                        Task { await viewModel.preemptAiLeases() }
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "hand.raised")
                                .font(.system(size: 12, weight: .regular))
                            Text(viewModel.localeStore.ui("lease.preempt"))
                                .font(.system(size: 12, weight: .medium))
                        }
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(
                            RoundedRectangle(cornerRadius: 7)
                                .fill(palette.statusAmberSubtle.swiftUIColor)
                        )
                    }
                    .buttonStyle(.plain)
                }

                ForEach(viewModel.isolatedProxies) { proxy in
                    HStack(spacing: 10) {
                        Text(proxy.listenAddr)
                            .font(.system(size: 12, weight: .medium, design: .monospaced))
                            .monospacedDigit()
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .ltrTechnicalField()
                        Text(proxy.outbound)
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Spacer()
                        Text(viewModel.localeStore.ui(
                            "lease.ttl_remaining",
                            params: ["secs": "\(viewModel.remainingSeconds(until: proxy.expiresAtMs))"]
                        ))
                        .font(.system(size: 12, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                }

                ForEach(viewModel.leases) { lease in
                    HStack(spacing: 10) {
                        Text(lease.actorId)
                            .font(.system(size: 12, weight: .medium, design: .monospaced))
                            .foregroundStyle(palette.textPrimary.swiftUIColor)
                            .ltrTechnicalField()
                        Text(lease.rule.outbound)
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary.swiftUIColor)
                        Spacer()
                        Text(viewModel.localeStore.ui(
                            "lease.ttl_remaining",
                            params: ["secs": "\(viewModel.remainingSeconds(until: lease.expiresAtMs))"]
                        ))
                        .font(.system(size: 12, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(palette.textMuted.swiftUIColor)
                    }
                }
            }
            .padding(.vertical, 14)
        }
    }

    private func pendingTransactionRow(_ tx: PendingTransaction) -> some View {
        HStack(spacing: 12) {
            Circle()
                .fill(palette.statusAmber.swiftUIColor)
                .frame(width: 7, height: 7)
            VStack(alignment: .leading, spacing: 2) {
                Text(viewModel.localeStore.ui("section.pending_tx"))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                Text("\(tx.txId) -> \(tx.proposedMode.rawValue) / \(tx.proposedOutbound)")
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(palette.textSecondary.swiftUIColor)
                    .ltrTechnicalField()
            }
            Spacer()
            Button(viewModel.localeStore.ui("tx.rollback")) {
                Task { await viewModel.rollbackPendingTransaction() }
            }
            .buttonStyle(.plain)
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(palette.statusDanger.swiftUIColor)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(RoundedRectangle(cornerRadius: 7).fill(palette.statusDangerSubtle.swiftUIColor))

            Button(viewModel.localeStore.ui("tx.confirm")) {
                Task { await viewModel.confirmPendingTransaction() }
            }
            .buttonStyle(.plain)
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(palette.accentContrast.swiftUIColor)
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(RoundedRectangle(cornerRadius: 7).fill(palette.accent.swiftUIColor))
        }
        .padding(.vertical, 14)
    }

    private var hairlineDivider: some View {
        Rectangle()
            .fill(palette.borderHairline.swiftUIColor)
            .frame(height: 1)
    }
}
