// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Page 1: Connect
/// Pure Apple-native macOS `Form.formStyle(.grouped)` with:
/// - Section 1: Native switch + current node & live speed + native segmented Routing Mode picker
/// - Section 2..N: Native grouped node list or macOS 14 `ContentUnavailableView`
/// - Native unified toolbar (Test Speed, + Add) and native `.searchable`
struct ConnectView: View {
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore

    private var masterSwitchBinding: Binding<Bool> {
        Binding(
            get: { viewModel.isSysProxyEnabled },
            set: { next in
                Task { await viewModel.setMasterSwitch(next) }
            }
        )
    }

    private var routingModeBinding: Binding<RoutingMode> {
        Binding(
            get: { viewModel.status?.mode ?? .rule },
            set: { next in
                Task { await viewModel.setMode(next) }
            }
        )
    }

    var body: some View {
        Form {
            Section {
                Toggle(isOn: masterSwitchBinding) {
                    HStack(spacing: 10) {
                        Circle()
                            .fill(
                                nativeConnectionDotColor(
                                    phase: viewModel.connectionPhase,
                                    isSysProxyEnabled: viewModel.isSysProxyEnabled
                                )
                            )
                            .frame(width: 9, height: 9)

                        VStack(alignment: .leading, spacing: 2) {
                            Text(currentNodeHeadline)
                                .font(.headline)
                                .lineLimit(1)

                            Text(
                                "↑ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.upBps)) · ↓ \(TrafficFormatter.formatSpeed(viewModel.trafficStats.downBps))"
                            )
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                            .ltrTechnicalField()
                        }
                    }
                }
                .toggleStyle(.switch)
                .disabled(viewModel.isTogglingSysProxy || viewModel.connectionPhase == .offline)

                Picker(localeStore.ui("connect.routing_mode"), selection: routingModeBinding) {
                    ForEach(RoutingMode.allCases) { mode in
                        Text(localeStore.ui("mode.\(mode.rawValue)"))
                            .tag(mode)
                    }
                }
                .pickerStyle(.segmented)
            }

            if viewModel.status?.pendingTx != nil {
                Section {
                    pendingTxRow
                }
            } else if viewModel.totalActiveAiGovernanceCount > 0 {
                Section {
                    aiCoGovernanceRow
                }
            }

            NodeListSectionView(viewModel: viewModel, localeStore: localeStore)
        }
        .formStyle(.grouped)
        .navigationTitle(localeStore.ui("nav.connect"))
        .searchable(
            text: $viewModel.nodeSearchQuery,
            placement: .toolbar,
            prompt: localeStore.ui("nodes.search_placeholder")
        )
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button {
                    Task { await viewModel.testLatency() }
                } label: {
                    Label(
                        localeStore.ui(viewModel.isTestingLatency ? "action.testing" : "action.speed_test"),
                        systemImage: "speedometer"
                    )
                }
                .disabled(viewModel.userNodes.isEmpty || viewModel.isTestingLatency)
                .help(localeStore.ui("action.speed_test"))

                Button {
                    viewModel.lastAddError = nil
                    viewModel.lastSubFetchResult = nil
                    viewModel.lastImportResult = nil
                    viewModel.isAddSheetPresented = true
                } label: {
                    Label(localeStore.ui("action.add"), systemImage: "plus")
                }
                .help(localeStore.ui("add.title"))
            }
        }
    }

    private var aiCoGovernanceRow: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(Color.orange)
                .frame(width: 7, height: 7)
            Text(localeStore.ui("ai.banner"))
                .font(.callout)
            Spacer()
            Button(localeStore.ui("ai.takeover")) {
                Task { await viewModel.preemptAiLeases() }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
    }

    private var pendingTxRow: some View {
        HStack(spacing: 8) {
            Circle()
                .fill(Color.accentColor)
                .frame(width: 7, height: 7)
            Text(localeStore.ui("tx.banner"))
                .font(.callout)
            Spacer()
            Button(localeStore.ui("tx.cancel")) {
                Task { await viewModel.rollbackPendingTransaction() }
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            Button(localeStore.ui("tx.confirm")) {
                Task { await viewModel.confirmPendingTransaction() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        }
    }

    private var currentNodeHeadline: String {
        guard viewModel.isSysProxyEnabled,
              let selected = viewModel.status?.selectedOutbound,
              !selected.isEmpty else {
            return localeStore.ui("status.disconnected")
        }
        if selected.lowercased() == "direct" {
            return localeStore.ui("mode.direct")
        }
        return selected
    }
}
