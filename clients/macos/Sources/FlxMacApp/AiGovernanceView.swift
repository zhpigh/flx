// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 3 (`AI`): Dedicated Human & AI Co-Governance workbench matching `mgo`'s AI console:
/// - Main stage: MCP / isolated exit metrics, active temporary AI leases, and audit activity trail
/// - Toggleable right inspector drawer (`协作与安全`): 3 kernel guardrails + bottom red-bordered
///   emergency takeover button (`紧急接管全部代理`) for instant 0ms Human preemption
struct AiGovernanceView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isSafetyDrawerPresented: Bool = true
    @State private var isInspectorBtnHovered: Bool = false
    @State private var isEmergencyHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var activeLeaseCount: Int {
        max(viewModel.status?.activeLeases ?? 0, viewModel.leases.count)
    }

    private var isolatedCount: Int {
        max(viewModel.status?.activeIsolatedProxies ?? 0, viewModel.isolatedProxies.count)
    }

    var body: some View {
        HStack(spacing: 0) {
            mainConsoleStage
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(palette.stage)

            if isSafetyDrawerPresented {
                Rectangle()
                    .fill(palette.hairline)
                    .frame(width: 0.5)
                    .frame(maxHeight: .infinity)

                safetyInspectorDrawer
                    .frame(width: 268)
                    .frame(maxHeight: .infinity)
                    .background(palette.listColumn)
            }
        }
    }

    // MARK: - Main AI Console Canvas

    private var mainConsoleStage: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 14) {
                HStack(alignment: .center) {
                    Text(localeStore.ui("ai.title"))
                        .font(.system(size: 20, weight: .semibold))
                        .tracking(-0.35)
                        .foregroundStyle(palette.textPrimary)

                    Spacer()

                    if !isSafetyDrawerPresented {
                        inspectorToggleButton
                    }
                }

                // Card 1: Status metrics + active lease list / idle ready message
                VStack(alignment: .leading, spacing: 14) {
                    HStack(spacing: 0) {
                        metricColumn(
                            label: localeStore.ui("ai.mcp_status"),
                            value: localeStore.ui("ai.mcp_ready"),
                            dotColor: viewModel.connectionPhase == .connected ? palette.statusGreen : palette.textTertiary
                        )

                        Rectangle()
                            .fill(palette.hairline)
                            .frame(width: 0.5, height: 34)

                        metricColumn(
                            label: localeStore.ui("ai.active_leases"),
                            value: "\(activeLeaseCount)",
                            dotColor: activeLeaseCount > 0 ? palette.statusAmber : nil
                        )

                        Rectangle()
                            .fill(palette.hairline)
                            .frame(width: 0.5, height: 34)

                        metricColumn(
                            label: localeStore.ui("ai.isolated_proxies"),
                            value: "\(isolatedCount)",
                            dotColor: isolatedCount > 0 ? palette.accent : nil
                        )
                    }

                    Rectangle()
                        .fill(palette.hairline)
                        .frame(height: 0.5)

                    if viewModel.leases.isEmpty && viewModel.isolatedProxies.isEmpty {
                        HStack(spacing: 8) {
                            CraftStatusDot(color: palette.statusGreen, size: 6)
                            Text(localeStore.ui("ai.idle_summary"))
                                .font(.system(size: 12.5))
                                .foregroundStyle(palette.textSecondary)
                            Spacer()
                        }
                    } else {
                        VStack(spacing: 8) {
                            ForEach(viewModel.leases) { lease in
                                HStack(spacing: 10) {
                                    CraftStatusDot(color: palette.statusAmber, size: 6)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(lease.reason.isEmpty ? lease.rule.id : lease.reason)
                                            .font(.system(size: 12.5, weight: .medium))
                                            .foregroundStyle(palette.textPrimary)
                                        Text("\(lease.actorId) · \(lease.rule.outbound)")
                                            .font(.system(size: 11))
                                            .foregroundStyle(palette.textSecondary)
                                    }
                                    Spacer()
                                    Text("\(viewModel.remainingSeconds(until: lease.expiresAtMs))s")
                                        .font(.system(size: 11.5, design: .monospaced))
                                        .foregroundStyle(palette.statusAmber)
                                        .ltrTechnicalField()
                                }
                            }
                        }
                    }
                }
                .padding(16)
                .craftElevatedCard(palette: palette, cornerRadius: 12)

                // Card 2: Recent Audit Activity
                VStack(alignment: .leading, spacing: 10) {
                    Text(localeStore.ui("ai.audit_title"))
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(palette.textPrimary)

                    if viewModel.auditEntries.isEmpty {
                        Text(localeStore.ui("settings.audit_empty"))
                            .font(.system(size: 12.5))
                            .foregroundStyle(palette.textSecondary)
                            .padding(.vertical, 8)
                    } else {
                        VStack(spacing: 0) {
                            ForEach(Array(viewModel.auditEntries.suffix(8).reversed().enumerated()), id: \.element.id) { idx, entry in
                                if idx > 0 {
                                    Rectangle()
                                        .fill(palette.hairline)
                                        .frame(height: 0.5)
                                }
                                HStack(spacing: 10) {
                                    let isAiActor = entry.actorId.lowercased().contains("ai")
                                        || entry.actorId.lowercased().contains("mcp")
                                    CraftStatusDot(
                                        color: isAiActor ? palette.statusAmber : palette.accent,
                                        size: 6
                                    )
                                    Text(entry.reason)
                                        .font(.system(size: 12.5))
                                        .foregroundStyle(palette.textPrimary)
                                        .lineLimit(1)
                                    Spacer(minLength: 8)
                                    CraftProtocolBadge(label: entry.actorId, palette: palette)
                                }
                                .padding(.vertical, 9)
                            }
                        }
                    }
                }
                .padding(16)
                .craftElevatedCard(palette: palette, cornerRadius: 12)
            }
            .padding(24)
        }
    }

    // MARK: - Right Safety & Co-Governance Inspector (`协作与安全`, mgo signature)

    private var safetyInspectorDrawer: some View {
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

                inspectorToggleButton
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

            // Bottom mgo-signature red-bordered Emergency Takeover button
            Button {
                Task { await viewModel.preemptAiLeases() }
            } label: {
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

    private var inspectorToggleButton: some View {
        Button {
            withAnimation(.easeInOut(duration: 0.16)) {
                isSafetyDrawerPresented.toggle()
            }
        } label: {
            Image(systemName: "sidebar.right")
                .font(.system(size: 13, weight: .regular))
                .foregroundStyle(isInspectorBtnHovered ? palette.textPrimary : palette.textSecondary)
                .frame(width: 26, height: 26)
                .background(
                    isInspectorBtnHovered ? palette.rowHoverFill : .clear,
                    in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                )
        }
        .buttonStyle(.plain)
        .help(localeStore.ui("inspector.toggle_help"))
        .onHover { isInspectorBtnHovered = $0 }
    }

    private func metricColumn(label: String, value: String, dotColor: Color?) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label)
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary)

            HStack(spacing: 6) {
                if let dotColor {
                    CraftStatusDot(color: dotColor, size: 6)
                }
                Text(value)
                    .font(.system(size: 16, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.textPrimary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
    }
}
