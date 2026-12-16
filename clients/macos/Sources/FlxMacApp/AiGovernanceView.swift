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

    var body: AnyView {
        flxErase {
        GeometryReader { geo in
            let drawerWidth: CGFloat = geo.size.width < 680 ? 236 : 268

            FlxHStack(spacing: 0) {
                mainConsoleStage
                    .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)
                    .flxFillBg(palette.stage)

                if isSafetyDrawerPresented {
                    Rectangle()
                        .fill(palette.hairline)
                        .flxFrame(width: 0.5)
                        .flxFlexFrame(maxHeight: .infinity)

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
                    .flxFrame(width: drawerWidth)
                    .flxFlexFrame(maxHeight: .infinity)
                    .flxFillBg(palette.listColumn)
                }
            }
        }
    }
    }

    // MARK: - Main AI Console Canvas

    private var mainConsoleStage: AnyView {
        let mcp = mcpStatusPresentation
        return AnyView(FlxScroll(.vertical, showsIndicators: false) {
            FlxVStack(alignment: .leading, spacing: 14) {
                FlxHStack(alignment: .center) {
                    flxText(localeStore.ui("ai.title"), 20, .semibold, palette.textPrimary)
                        .flxTrack(-0.35)

                    Spacer()

                    if !isSafetyDrawerPresented {
                        inspectorToggleButton
                    }
                }

                // Card 1: Status metrics + active leases & isolated exit proxies
                FlxVStack(alignment: .leading, spacing: 14) {
                    FlxHStack(spacing: 0) {
                        metricColumn(
                            label: localeStore.ui("ai.mcp_status"),
                            value: mcp.label,
                            dotColor: mcp.dot
                        )

                        Rectangle()
                            .fill(palette.hairline)
                            .flxFrame(width: 0.5, height: 34)

                        metricColumn(
                            label: localeStore.ui("ai.active_leases"),
                            value: "\(activeLeaseCount)",
                            dotColor: activeLeaseCount > 0 ? palette.statusAmber : nil
                        )

                        Rectangle()
                            .fill(palette.hairline)
                            .flxFrame(width: 0.5, height: 34)

                        metricColumn(
                            label: localeStore.ui("ai.isolated_proxies"),
                            value: "\(isolatedCount)",
                            dotColor: isolatedCount > 0 ? palette.statusAmber : nil
                        )
                    }

                    flxDivider(palette.hairline)

                    if viewModel.leases.isEmpty && viewModel.isolatedProxies.isEmpty {
                        FlxHStack(spacing: 8) {
                            CraftStatusDot(color: mcp.dot, size: 6)
                            Text(
                                viewModel.connectionPhase == .connected
                                    ? localeStore.ui("ai.idle_summary")
                                    : localeStore.ui("status.offline")
                            )
                            .flxSetFont(flxFont(12.5))
                            .flxFg(palette.textSecondary)
                            Spacer()
                        }
                    } else {
                        activeAiResourcesList
                    }
                }
                .flxPad(16)
                .craftElevatedCard(palette: palette, cornerRadius: 12)

                // Card 2: Recent Audit Activity
                FlxVStack(alignment: .leading, spacing: 10) {
                    flxText(localeStore.ui("ai.audit_title"), 13, .semibold, palette.textPrimary)

                    if viewModel.auditEntries.isEmpty {
                        flxText(localeStore.ui("settings.audit_empty"), 12.5, .regular, palette.textSecondary)
                            .flxPad(.vertical, 8)
                    } else {
                        flxVList(spacing: 0, viewModel.auditEntries.suffix(8).reversed().enumerated().flatMap { idx, entry -> [AnyView] in
                            let isAiActor = entry.actorId.lowercased().contains("ai")
                                || entry.actorId.lowercased().contains("mcp")
                            let row = FlxHStack(spacing: 10) {
                                CraftStatusDot(
                                    color: isAiActor ? palette.statusAmber : palette.accent,
                                    size: 6
                                )
                                flxText(entry.reason, 12.5, .regular, palette.textPrimary)
                                    .flxLineLimit(1)
                                Spacer(minLength: 8)
                                CraftProtocolBadge(
                                    label: viewModel.displayActorLabel(entry.actorId),
                                    palette: palette
                                )
                            }
                            .flxPad(.vertical, 9)
                            return idx > 0 ? [flxDivider(palette.hairline), row] : [row]
                        })
                    }
                }
                .flxPad(16)
                .craftElevatedCard(palette: palette, cornerRadius: 12)
            }
            .flxPad(24)
        }
        .clipped())
    }

    private var activeAiResourcesList: AnyView {
        var rows: [AnyView] = viewModel.leases.map { lease in
            FlxHStack(spacing: 10) {
                CraftStatusDot(color: palette.statusAmber, size: 6)
                FlxVStack(alignment: .leading, spacing: 2) {
                    flxText(lease.reason.isEmpty ? lease.rule.id : lease.reason, 12.5, .medium, palette.textPrimary)
                        .flxLineLimit(1)
                    flxText("\(viewModel.displayActorLabel(lease.actorId)) · \(viewModel.displayOutboundName(lease.rule.outbound))", 11, .regular, palette.textSecondary)
                        .flxLineLimit(1)
                }
                Spacer(minLength: 8)
                flxText("\(viewModel.remainingSeconds(until: lease.expiresAtMs))s", 11.5, .regular, palette.statusAmber, .monospaced)
                    .ltrTechnicalField()
            }
        }
        if !viewModel.leases.isEmpty && !viewModel.isolatedProxies.isEmpty {
            rows.append(flxDivider(palette.hairline))
        }
        rows.append(contentsOf: viewModel.isolatedProxies.map { proxy in
            FlxHStack(spacing: 10) {
                CraftStatusDot(color: palette.statusAmber, size: 6)
                FlxVStack(alignment: .leading, spacing: 2) {
                    flxText(proxy.reason.isEmpty ? proxy.listenAddr : proxy.reason, 12.5, .medium, palette.textPrimary)
                        .flxLineLimit(1)
                    flxText("\(viewModel.displayActorLabel(proxy.actorId)) · \(proxy.listenAddr) · \(viewModel.displayOutboundName(proxy.outbound))", 11, .regular, palette.textSecondary, .monospaced)
                        .flxLineLimit(1)
                        .ltrTechnicalField()
                }
                Spacer(minLength: 8)
                flxText("\(viewModel.remainingSeconds(until: proxy.expiresAtMs))s", 11.5, .regular, palette.statusAmber, .monospaced)
                    .ltrTechnicalField()
            }
        })
        return flxVList(spacing: 10, rows)
    }

    private var inspectorToggleButton: AnyView {
        FlxBtn {
            withAnimation(.easeInOut(duration: 0.16)) {
                isSafetyDrawerPresented.toggle()
            }
        } label: {
            flxIcon("sidebar.right", 13, .regular, isInspectorBtnHovered ? palette.textPrimary : palette.textSecondary)
                .flxFrame(width: 26, height: 26)
                .craftBg(isInspectorBtnHovered ? palette.rowHoverFill : .clear, radius: 6)
        }
        .flxHelp(localeStore.ui("inspector.toggle_help"))
        .flxHover { isInspectorBtnHovered = $0 }
    }

    private func metricColumn(label: String, value: String, dotColor: Color?) -> AnyView {
        FlxVStack(alignment: .leading, spacing: 4) {
            flxText(label, 11.5, .regular, palette.textSecondary)

            FlxHStack(spacing: 6) {
                if let dotColor {
                    CraftStatusDot(color: dotColor, size: 6)
                }
                flxText(value, 15, .semibold, palette.textPrimary, .monospaced)
                    .flxLineLimit(1)
            }
        }
        .flxFlexFrame(maxWidth: .infinity, alignment: .leading)
        .flxPad(.horizontal, 10)
    }
}
