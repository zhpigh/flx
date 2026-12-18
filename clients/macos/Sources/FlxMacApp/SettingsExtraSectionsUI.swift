// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Compact `@MainActor` builders for Settings -> `Proxy & Routing` and `Mesh Network`
/// (Strategy B pure monochrome, single listen-port truth source, zero extra View structs).
@MainActor
enum SettingsExtraSectionsUI {
    @inline(never)
    static func proxyRoutingSection(
        viewModel: AppViewModel,
        localeStore: GlobalLocaleStore,
        palette p: FlxCraftPalette,
        openMainWindow: (() -> Void)?,
        onSaved: @escaping () -> Void
    ) -> AnyView {
        let modes = RoutingMode.allCases
        let curMode = viewModel.icebergEffectiveValue(for: "routing.mode").stringValue ?? viewModel.globalPreferredMode.rawValue
        let activeExit = viewModel.routableUserNodes.isEmpty
            ? localeStore.ui("iceberg.val.auto")
            : viewModel.defaultExitDisplayName()
        let listenAddr = viewModel.resolvedListenAddress

        let controlCard = stackedCard(title: localeStore.ui("settings.proxy.section_control"), p: p, rows: [
            labeledRow(icon: "power.circle", title: localeStore.ui("settings.sysproxy_state"), p: p, trailing: flxHList(spacing: 8, [
                CraftStatusDot(color: viewModel.isSysProxyEnabled ? p.statusGreen : p.textTertiary, size: 6),
                flxText(localeStore.ui(viewModel.isSysProxyEnabled ? "settings.sysproxy_on" : "settings.sysproxy_off"), 12, .regular, p.textSecondary),
                CraftToggleSwitch(isOn: viewModel.isSysProxyEnabled, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: localeStore.ui("settings.sysproxy_state")) { next in
                    viewModel.requestMasterSwitchFromUI(next); onSaved()
                }
            ])).flxPad(.horizontal, 16).flxFrame(height: 50),
            labeledRow(icon: "network", title: localeStore.ui("settings.local_proxy"), p: p, trailing: flxHList(spacing: 8, [
                flxText(listenAddr, 12, .medium, p.textPrimary, .monospaced).ltrTechnicalField(),
                CraftBorderedButton(title: localeStore.ui("settings.proxy.copy_addr"), height: 28, horizontalPadding: 12, palette: p, disabled: listenAddr == "—") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(listenAddr, forType: .string)
                    onSaved()
                }
            ])).flxPad(.horizontal, 16).flxFrame(height: 50),
            specToggleRow(key: "capture.tun_enabled", icon: "shield", vm: viewModel, loc: localeStore, p: p, onSaved: onSaved)
        ])

        let routingCard = stackedCard(title: localeStore.ui("settings.proxy.section_routing"), p: p, rows: [
            labeledRow(icon: "arrow.triangle.branch", title: localeStore.ui("flx.cfg.routing.mode.label"), p: p, trailing: flxSegmented(
                labels: modes.map { localeStore.ui("mode.\($0.rawValue)") },
                selected: modes.firstIndex(where: { $0.rawValue == curMode }) ?? 0,
                palette: p
            ) { sel in
                flxTask { await viewModel.requestIcebergSet(key: "routing.mode", value: .string(modes[sel].rawValue), reason: "settings routing mode"); onSaved() }
            }).flxPad(.horizontal, 16).flxFrame(height: 50),
            labeledRow(icon: "globe", title: localeStore.ui("flx.cfg.routing.exit_outbound.label"), p: p, trailing: flxHList(spacing: 8, [
                flxText(activeExit, 12, .medium, p.textSecondary).flxLineLimit(1),
                CraftBorderedButton(title: localeStore.ui("nav.nodes"), height: 28, horizontalPadding: 12, palette: p) {
                    viewModel.selectPage(.connect); openMainWindow?()
                }
            ])).flxPad(.horizontal, 16).flxFrame(height: 50),
            labeledRow(icon: "arrow.left.arrow.right", title: localeStore.ui("liveconn.open_entry"), p: p, trailing: CraftBorderedButton(
                title: localeStore.ui("liveconn.open_entry"), height: 28, horizontalPadding: 12, palette: p
            ) {
                viewModel.openLiveConnectionsSheet(); openMainWindow?()
            }).flxPad(.horizontal, 16).flxFrame(height: 50),
            labeledRow(
                icon: "arrow.triangle.2.circlepath",
                title: localeStore.ui("settings.auto_refresh_subs"),
                hint: localeStore.ui("settings.auto_refresh_subs_hint"),
                p: p,
                trailing: CraftToggleSwitch(isOn: viewModel.autoRefreshSubscriptionsEnabled, activeColor: p.accent, palette: p, compact: true) { next in
                    viewModel.setAutoRefreshSubscriptions(next); onSaved()
                }
            ).flxPad(flxEdge(16, 11)),
            specToggleRow(key: "routing.sniffing", icon: "magnifyingglass", vm: viewModel, loc: localeStore, p: p, onSaved: onSaved),
            specToggleRow(key: "dns.fake_ip", icon: "globe.badge.chevron.backward", vm: viewModel, loc: localeStore, p: p, onSaved: onSaved),
            specToggleRow(key: "routing.strict_hold", icon: "lock.shield", vm: viewModel, loc: localeStore, p: p, onSaved: onSaved)
        ])

        return flxVList(alignment: .leading, spacing: 16, [controlCard, routingCard])
    }

    @inline(never)
    static func meshSection(
        viewModel: AppViewModel,
        localeStore: GlobalLocaleStore,
        palette p: FlxCraftPalette,
        openMainWindow: (() -> Void)?,
        onSaved: @escaping () -> Void
    ) -> AnyView {
        let liq = viewModel.liquidStatus
        let onlinePeers = viewModel.meshPeers.filter { $0.linkTruth.isVerified }.count
        let totalPeers = max(viewModel.meshPeers.count, liq?.pairedNodesCount ?? 0)
        let localName = (liq?.localNodeId.isEmpty == false) ? (liq?.localNodeId ?? "flx") : Host.current().localizedName ?? "Mac"
        let sharePolicies = ShareEgressPolicy.allCases
        let curShare = liq?.shareEgress ?? .auto

        let statusCard = stackedCard(title: localeStore.ui("settings.mesh.status_title"), p: p, rows: [
            labeledRow(
                icon: "laptopcomputer.and.iphone",
                title: localName,
                hint: localeStore.ui("settings.mesh.peers_summary", params: ["online": "\(onlinePeers)", "total": "\(totalPeers)"]),
                p: p,
                trailing: flxHList(spacing: 8, [
                    onlinePeers > 0 ? CraftStatusDot(color: p.statusGreen, size: 6) : AnyView(EmptyView()),
                    CraftBorderedButton(title: localeStore.ui("settings.mesh.manage_devices"), height: 28, horizontalPadding: 12, palette: p) {
                        viewModel.selectPage(.devices); openMainWindow?()
                    }
                ])
            ).flxPad(flxEdge(16, 12)),
            labeledRow(
                icon: "arrow.triangle.branch",
                title: localeStore.ui("settings.mesh.egress_share"),
                p: p,
                trailing: flxSegmented(
                    labels: sharePolicies.map { localeStore.ui($0.copyKey) },
                    selected: sharePolicies.firstIndex(of: curShare) ?? 0,
                    palette: p,
                    compact: true
                ) { idx in
                    flxTask { await viewModel.setShareEgressPolicy(sharePolicies[idx]); onSaved() }
                }
            ).flxPad(.horizontal, 16).flxFrame(height: 48)
        ])

        let circles = viewModel.wave3031.circles
        let activeCircle = viewModel.activeSelectedCircle
        let circleSummary = localeStore.ui("settings.mesh.circles_summary", params: [
            "count": "\(max(1, circles.count))",
            "name": activeCircle?.displayName ?? localeStore.ui("nav.mesh")
        ])
        var circleRows: [AnyView] = [
            labeledRow(
                icon: "person.2",
                title: localeStore.ui("settings.mesh.circles_title"),
                hint: circleSummary,
                p: p,
                trailing: CraftBorderedButton(title: localeStore.ui("settings.mesh.manage_devices"), height: 28, horizontalPadding: 12, palette: p) {
                    viewModel.selectPage(.devices); openMainWindow?()
                }
            ).flxPad(flxEdge(16, 12))
        ]
        if circles.count > 1 {
            let pills = flxHList(spacing: 6, circles.map { c in
                let sel = c.circleId == activeCircle?.circleId
                return _flxPlainBtn(
                    flxText(c.displayName, 11.5, sel ? .semibold : .medium, sel ? p.sidebarSelectedText : p.textSecondary)
                        .flxPad(.horizontal, 10).flxFrame(height: 24)
                        .craftBoxSurface(fill: sel ? p.tileSelectedFill : p.badgeFill, border: sel ? p.tileSelectedBorder : .clear, radius: 6, lineWidth: 0.5)
                ) { viewModel.wave3031.selectedCircleId = c.circleId }
            })
            circleRows.append(flxHList(spacing: 8, [pills, flxSpacer()]).flxPad(flxEdge(16, 10)))
        }
        let circlesCard = stackedCard(title: localeStore.ui("settings.mesh.circles_title"), p: p, rows: circleRows)
        return flxVList(alignment: .leading, spacing: 16, [statusCard, circlesCard])
    }

    @inline(never)
    private static func specToggleRow(
        key: String,
        icon: String,
        vm: AppViewModel,
        loc: GlobalLocaleStore,
        p: FlxCraftPalette,
        onSaved: @escaping () -> Void
    ) -> AnyView {
        let val = vm.icebergEffectiveValue(for: key).boolValue ?? false
        return labeledRow(
            icon: icon,
            title: loc.ui("flx.cfg.\(key).label"),
            hint: loc.ui("flx.cfg.\(key).desc"),
            p: p,
            trailing: CraftToggleSwitch(isOn: val, activeColor: p.accent, palette: p, compact: true) { next in
                flxTask { await vm.requestIcebergSet(key: key, value: .bool(next), reason: "settings proxy toggle"); onSaved() }
            }
        ).flxPad(flxEdge(16, 10))
    }

    @inline(never)
    private static func stackedCard(title: String, p: FlxCraftPalette, rows: [AnyView]) -> AnyView {
        var stacked: [AnyView] = []
        for idx in 0..<rows.count {
            if idx > 0 { stacked.append(flxDivider(p.hairline).flxPad(.horizontal, 16)) }
            stacked.append(rows[idx])
        }
        return flxVList(alignment: .leading, spacing: 8, [
            flxText(title, 11.5, .medium, p.textSecondary).flxPad(.leading, 4),
            flxVList(spacing: 0, stacked).craftElevatedCard(palette: p, cornerRadius: 12)
        ])
    }

    @inline(never)
    private static func labeledRow(icon: String, title: String, hint: String? = nil, p: FlxCraftPalette, trailing: AnyView) -> AnyView {
        let textPart: AnyView = hint.map { h in
            flxVList(alignment: .leading, spacing: 2, [
                flxText(title, 13, .medium, p.textPrimary).flxLineLimit(1),
                flxText(h, 11, .regular, p.textTertiary).flxLineLimit(1)
            ])
        } ?? flxText(title, 13, .medium, p.textPrimary).flxLineLimit(1)
        return flxHList(alignment: .center, spacing: 12, [
            flxHList(spacing: 8, [flxIcon(icon, 13.5, .regular, p.textSecondary).flxFrame(width: 18), textPart]),
            flxSpacer(12), trailing
        ])
    }
}
