// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 3 (`AI`): Dedicated Human & AI Co-Governance workbench matching `mgo`'s AI console:
/// - Main stage: truthful MCP status, active leases AND isolated exit proxies, and audit trail
/// - Toggleable right inspector drawer (`协作与安全`): 3 kernel guardrails + bottom red-bordered
///   emergency takeover button (`紧急接管全部代理`) for instant 0ms Human preemption
struct AiGovernanceView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    @State private var isSafetyDrawerPresented: Bool = true
    @State private var isInspectorBtnHovered: Bool = false

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    private var activeLeaseCount: Int {
        max(viewModel.status?.activeLeases ?? 0, viewModel.leases.count)
    }

    private var isolatedCount: Int {
        max(viewModel.status?.activeIsolatedProxies ?? 0, viewModel.isolatedProxies.count)
    }

    private var mcpStatusPresentation: (label: String, dot: Color) {
        switch viewModel.connectionPhase {
        case .connected:
            return (localeStore.ui("ai.mcp_ready"), palette.statusGreen)
        case .connecting, .reconnecting:
            return (localeStore.ui("status.reconnecting"), palette.statusAmber)
        case .offline:
            return (localeStore.ui("status.disconnected"), palette.statusRed)
        }
    }

    var body: some View {
        GeometryReader { geo in
            let drawerWidth: CGFloat = geo.size.width < 680 ? 236 : 268

            HStack(spacing: 0) {
                mainConsoleStage
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(palette.stage)

                if isSafetyDrawerPresented {
                    Rectangle()
                        .fill(palette.hairline)
                        .frame(width: 0.5)
                        .frame(maxHeight: .infinity)

                    AiSafetyInspectorDrawer(
                        palette: palette,
                        localeStore: localeStore,
                        onToggleClose: {
                            withAnimation(.easeInOut(duration: 0.16)) {
                                isSafetyDrawerPresented = false
                            }
                        },
                        onEmergencyTakeover: {
                            Task { await viewModel.preemptAiLeases() }
                        }
                    )
                    .frame(width: drawerWidth)
                    .frame(maxHeight: .infinity)
                    .background(palette.listColumn)
                }
            }
        }
    }

    // MARK: - Main AI Console Canvas

    private var mainConsoleStage: some View {
        let mcp = mcpStatusPresentation
        return ScrollView(.vertical, showsIndicators: false) {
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

                if let message = viewModel.bannerMessage, !message.isEmpty {
                    HStack(spacing: 8) {
                        CraftStatusDot(
                            color: viewModel.isBannerError ? palette.statusRed : palette.statusAmber,
                            size: 6
                        )
                        Text(message)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(palette.textPrimary)
                            .lineLimit(1)
                        Spacer(minLength: 6)
                        Button {
                            viewModel.bannerMessage = nil
                            viewModel.isBannerError = false
                        } label: {
                            Image(systemName: "xmark")
                                .font(.system(size: 10, weight: .semibold))
                                .foregroundStyle(palette.textTertiary)
                                .frame(width: 20, height: 20)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(.horizontal, 14)
                    .frame(height: 36)
                    .craftElevatedCard(palette: palette, cornerRadius: 10)
                }

                // Card 1: Status metrics + active leases & isolated exit proxies
                VStack(alignment: .leading, spacing: 14) {
                    HStack(spacing: 0) {
                        metricColumn(
                            label: localeStore.ui("ai.mcp_status"),
                            value: mcp.label,
                            dotColor: mcp.dot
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
                            CraftStatusDot(color: mcp.dot, size: 6)
                            Text(
                                viewModel.connectionPhase == .connected
                                    ? localeStore.ui("ai.idle_summary")
                                    : localeStore.ui("status.offline")
                            )
                            .font(.system(size: 12.5))
                            .foregroundStyle(palette.textSecondary)
                            Spacer()
                        }
                    } else {
                        activeAiResourcesList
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
        .clipped()
    }

    private var activeAiResourcesList: some View {
        VStack(spacing: 10) {
            ForEach(viewModel.leases) { lease in
                HStack(spacing: 10) {
                    CraftStatusDot(color: palette.statusAmber, size: 6)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(lease.reason.isEmpty ? lease.rule.id : lease.reason)
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(palette.textPrimary)
                            .lineLimit(1)
                        Text("\(lease.actorId) · \(lease.rule.outbound)")
                            .font(.system(size: 11))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                    }
                    Spacer(minLength: 8)
                    Text("\(viewModel.remainingSeconds(until: lease.expiresAtMs))s")
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(palette.statusAmber)
                        .ltrTechnicalField()
                }
            }

            if !viewModel.leases.isEmpty && !viewModel.isolatedProxies.isEmpty {
                Rectangle()
                    .fill(palette.hairline)
                    .frame(height: 0.5)
            }

            ForEach(viewModel.isolatedProxies) { proxy in
                HStack(spacing: 10) {
                    CraftStatusDot(color: palette.accent, size: 6)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(proxy.reason.isEmpty ? proxy.listenAddr : proxy.reason)
                            .font(.system(size: 12.5, weight: .medium))
                            .foregroundStyle(palette.textPrimary)
                            .lineLimit(1)
                        Text("\(proxy.actorId) · \(proxy.listenAddr) · \(proxy.outbound)")
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(palette.textSecondary)
                            .lineLimit(1)
                            .ltrTechnicalField()
                    }
                    Spacer(minLength: 8)
                    Text("\(viewModel.remainingSeconds(until: proxy.expiresAtMs))s")
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(palette.accent)
                        .ltrTechnicalField()
                }
            }
        }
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
                    .font(.system(size: 15, weight: .semibold, design: .monospaced))
                    .foregroundStyle(palette.textPrimary)
                    .lineLimit(1)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 10)
    }
}
