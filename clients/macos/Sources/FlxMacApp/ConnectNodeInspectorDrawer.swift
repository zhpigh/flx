// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Optional right detail inspector drawer for `ConnectView`, matching `mgo`'s clean right panel.
struct ConnectNodeInspectorDrawer: View {
    @ObservedObject var viewModel: AppViewModel
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore
    var drawerWidth: CGFloat = 224
    let onClose: () -> Void

    @State private var isToggleHovered: Bool = false

    var body: some View {
        let activeNode = viewModel.activeOutboundNode
        let latDisplay = activeNode.map { viewModel.latencyDisplay(for: $0) } ?? .untested

        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(localeStore.ui("inspector.node_details"))
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(palette.textPrimary)

                Spacer()

                Button(action: onClose) {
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
            .padding(.top, 14)
            .padding(.horizontal, 14)
            .padding(.bottom, 12)

            Rectangle()
                .fill(palette.hairline)
                .frame(height: 0.5)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
                    if let node = activeNode {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(node.name)
                                .font(.system(size: 14, weight: .semibold))
                                .foregroundStyle(palette.textPrimary)
                                .lineLimit(2)

                            HStack(spacing: 6) {
                                CraftProtocolBadge(label: node.protocolShortBadge, palette: palette)
                                Text(latencyText(for: latDisplay, localeStore: localeStore))
                                    .font(.system(size: 11.5, design: .monospaced))
                                    .foregroundStyle(craftLatencyColor(for: latDisplay, palette: palette))
                                    .ltrTechnicalField()
                            }
                        }

                        VStack(spacing: 0) {
                            detailRow(
                                label: localeStore.ui("inspector.protocol"),
                                value: node.protocolShortBadge,
                                monospaced: true
                            )
                            hairlineDivider
                            detailRow(
                                label: localeStore.ui("inspector.group"),
                                value: node.group ?? localeStore.ui("nodes.default_group")
                            )
                            hairlineDivider
                            detailRow(
                                label: localeStore.ui("inspector.server"),
                                value: node.server.isEmpty ? "—" : "\(node.server):\(node.port)",
                                monospaced: true
                            )
                            hairlineDivider
                            detailRow(
                                label: localeStore.ui("settings.local_proxy"),
                                value: viewModel.status?.mixedListen ?? "—",
                                monospaced: true
                            )
                            hairlineDivider
                            detailRow(
                                label: localeStore.ui("inspector.active_conns"),
                                value: "\(viewModel.trafficStats.activeConnections)",
                                monospaced: true
                            )
                        }
                        .padding(.horizontal, 12)
                        .craftElevatedCard(palette: palette, cornerRadius: 10)

                        HStack(spacing: 8) {
                            CraftBorderedButton(
                                title: localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                                systemImage: "speedometer",
                                height: 28,
                                horizontalPadding: 10,
                                palette: palette,
                                disabled: viewModel.isTestingLatency
                            ) {
                                Task { await viewModel.testLatency(names: [node.name]) }
                            }

                            CraftBorderedButton(
                                title: localeStore.ui("connect.tab_heal"),
                                systemImage: "stethoscope",
                                height: 28,
                                horizontalPadding: 10,
                                palette: palette,
                                disabled: viewModel.isHealing
                            ) {
                                Task { await viewModel.runSelfHeal() }
                            }
                        }
                    } else {
                        Text(localeStore.ui("nodes.empty_hint"))
                            .font(.system(size: 12))
                            .foregroundStyle(palette.textSecondary)
                    }
                }
                .padding(14)
            }
            .clipped()
        }
        .frame(width: drawerWidth)
        .frame(maxHeight: .infinity)
        .background(palette.listColumn)
    }

    private var hairlineDivider: some View {
        Rectangle()
            .fill(palette.hairline)
            .frame(height: 0.5)
    }

    private func detailRow(label: String, value: String, monospaced: Bool = false) -> some View {
        HStack(spacing: 8) {
            Text(label)
                .font(.system(size: 11.5))
                .foregroundStyle(palette.textSecondary)
                .lineLimit(1)

            Spacer(minLength: 6)

            Text(value)
                .font(monospaced ? .system(size: 11.5, design: .monospaced) : .system(size: 11.5, weight: .medium))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(1)
                .truncationMode(.middle)
                .ltrTechnicalField()
        }
        .padding(.vertical, 8)
    }
}
