// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Gentle, zero-noise macOS firewall diagnostic banner shown at the top of `DevicesView`
/// ONLY when `firewall.diagnose` reports `.blocked` (or briefly green after recheck passes).
@MainActor @inline(never)
func DevicesFirewallBannerCard(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    if viewModel.showFirewallClearedBanner {
        return flxH3(8, palette.dot(28, 6.5), palette.u(localeStore, _Uk.fw_cleared_title, _fs(25, 1, 28)), flxSpacer(4)).flxCard(palette, 14, 11)
    }
    guard let diag = viewModel.firewallDiagnosis, diag.status == .blocked else { return AnyView(EmptyView()) }
    var rows: [AnyView] = [
        flxH3(8, palette.dot(29, 6.5), palette.u(localeStore, _Uk.fw_blocked_title, _fs(26, 2, 21)), flxSpacer(8))
    ]
    if !diag.summary.isEmpty {
        rows.append(palette.t(diag.summary, _fs(23, 0, 22, 2)))
    }
    if !diag.guidanceSteps.isEmpty {
        rows.append(flxVL(4, diag.guidanceSteps.map { step in
            flxHList(alignment: .top, spacing: 6, [
                palette.m("\(step.step).", _fs(22, 2, 23)).flxFrame(width: 14, alignment: .trailing).ltrTechnicalField(),
                palette.t(step.text, _fs(23, 0, 22, 2))
            ])
        }))
    }
    var btns: [AnyView] = []
    if let rawLink = diag.settingsDeepLink, FlxPermissionDeepLink.isAllowed(rawLink) {
        btns.append(palette.ub(localeStore, _Uk.fw_open_settings, "gearshape", _bf(28, 10, 24, false, false)) {
            _ = viewModel.permissionCenter.openValidatedDeepLink(rawLink)
        })
    }
    btns.append(palette.bt(localeStore.ui(viewModel.isRecheckingFirewall ? "fw.rechecking" : "fw.recheck"), "arrow.clockwise", _bf(28, 10, 24, false, viewModel.isRecheckingFirewall)) { _ = await viewModel.recheckFirewall() })
    btns.append(flxSpacer())
    rows.append(flxHL(8, btns))
    return flxVL(10, rows).flxCard(palette, 14, 14)
}

/// First-time pairing approval card shown on `DevicesView` when incoming requests await human consent.
@MainActor @inline(never)
func DevicesPendingApprovalsCard(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    guard !viewModel.pendingPairRequests.isEmpty else { return AnyView(EmptyView()) }
    var rows: [AnyView] = []
    for (idx, req) in viewModel.pendingPairRequests.enumerated() {
        if idx > 0 { rows.append(palette.div()) }
        rows.append(flxH4(10, flxV2(2, palette.t(req.deviceName, _fs(26, 1, 21, 1)), palette.m(String(req.pubkeyFingerprint.prefix(20)), _fs(21, 0, 23, 5))), flxSpacer(8), palette.ubt(localeStore, _Uk.devices_reject, nil, _bf(26, 10, 24, false, viewModel.isMutatingPeerLifecycle)) { await viewModel.rejectPairRequest(req) }, palette.upbt(localeStore, _Uk.devices_approve_trust, nil, _bf(26, 10, 23, false, viewModel.isMutatingPeerLifecycle)) { _ = await viewModel.approvePairRequest(req) }).flxPad(.vertical, 8))
    }
    return flxV2(10, flxH4(6, palette.dot(29), palette.u(localeStore, _Uk.devices_pending_title, _fs(26, 2, 21)), palette.m("\(viewModel.pendingPairRequests.count)", _fs(22, 2, 29))
                .flxPadH(6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField(), flxSpacer()), flxVC(0, rows)).flxCard(palette, 14, 14)
}

/// Right-stage selected device card & Share Egress toggle for `DevicesView`.
@MainActor @inline(never)
func DevicesSelectedDeviceCard(
    viewModel: AppViewModel,
    selectedDevice: UnifiedMeshDevice?,
    shareEnabled: Bool,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onOpenPair: @escaping (Bool) -> Void
) -> AnyView {
    let deviceHeaderInfo: AnyView
    if let device = selectedDevice {
        var meta: [AnyView] = [
            palette.t(DevicesDisplayHelper.statusLabel(device, localeStore: localeStore), _fs(24, 0, 22, 9)),
            palette.t("·", _fs(24, 0, 23))
        ]
        if device.isConnected {
            meta.append(
                palette.n(viewModel.meshDevicePathSummary(for: device), _fs(24, 0, 22))
                    .flxLineLimit(1).flxNoWrap().ltrTechnicalField()
            )
        } else {
            meta.append(palette.u(localeStore, _Uk.devices_trust_retained, _fs(24, 0, 22, 9)))
        }
        deviceHeaderInfo = flxV2(4, flxH2(8, palette.t(device.name, _fs(40, 2, 21)).flxTrack(-0.35).flxLineLimit(1).flxNoWrap(), CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 6)), flxHL(7, meta).flxNoWrap())
    } else {
        deviceHeaderInfo = flxV2(4, palette.u(localeStore, _Uk.devices_title, _fs(38, 2, 21)).flxTrack(-0.3).flxLineLimit(1).flxNoWrap(), palette.u(localeStore, "devices.empty_hint", _fs(24, 0, 22, 1)))
    }

    var btns: [AnyView] = []
    if let device = selectedDevice {
        btns.append(palette.b(V1Copy.t(localeStore, "编辑"), "pencil", _bf(28, 10, 24, false, false)) {
            viewModel.openMeshDeviceEditModal(selfDevice: false, peer: device)
        })
        if device.isConnected {
            btns.append(palette.ubt(localeStore, _Uk.devices_disconnect, "bolt.slash", _bf(28, 12, 24, false, viewModel.isMutatingPeerLifecycle)) { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) })
        } else {
            btns.append(palette.upbt(localeStore, _Uk.devices_reconnect, "arrow.triangle.2.circlepath", _bf(28, 12, 24, false, viewModel.isMutatingPeerLifecycle)) { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) })
        }
        btns.append(palette.ub(localeStore, "devices.enter_code_btn", "keyboard") { onOpenPair(true) })
        btns.append(palette.ub(localeStore, _Uk.devices_pair_btn, "qrcode") { onOpenPair(false) })
    } else {
        btns.append(palette.b(V1Copy.t(localeStore, "本机设置"), "pencil", _bf(30, 12, 24, false, false)) {
            viewModel.openMeshDeviceEditModal(selfDevice: true)
        })
        btns.append(palette.ub(localeStore, "devices.enter_code_btn", "keyboard", _bf(30, 12, 24, false, false)) { onOpenPair(true) })
        btns.append(palette.upb(localeStore, "devices.pair_my_device_cta", "qrcode", _bf(30, 12, 24, false, false)) { onOpenPair(false) })
    }
    let deviceActionButtons = flxHL(6, btns).flxNoWrap()

    var cardRows: [AnyView] = [
        AnyView(ViewThatFits(in: .horizontal) {
            flxH3(10, deviceHeaderInfo, flxSpacer(8), deviceActionButtons)
            flxV2(10, deviceHeaderInfo, deviceActionButtons)
        })
    ]
    if let device = selectedDevice {
        cardRows.append(palette.div())
        cardRows.append(flxV2(8, flxH4(8, palette.u(localeStore, _Uk.devices_realtime_path_label, _fs(24, 0, 22, 1)), flxSpacer(8), CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5), palette.n(viewModel.meshDevicePathSummary(for: device), _fs(24, 1, 21))
                    .flxLineLimit(1).ltrTechnicalField()), flxH3(8, palette.u(localeStore, _Uk.devices_circle_egress_label, _fs(24, 0, 22, 1)), flxSpacer(8), flxText(viewModel.meshCircleEgressSummary(), 12, .medium, shareEnabled || viewModel.activeSelectedCircle?.isVpnShareEnabled == true ? palette.textPrimary : palette.textSecondary)
                    .flxLineLimit(1, trunc: .tail))))
    }
    cardRows.append(palette.div())
    cardRows.append(flxH3(12, flxV2(2, palette.u(localeStore, _Uk.devices_share_toggle, _fs(26, 1, 21)), palette.u(localeStore, _Uk.devices_share_hint, _fs(23, 0, 22))), flxSpacer(8), CraftToggleSwitch(isOn: shareEnabled, activeColor: palette.accent, palette: palette, disabled: viewModel.isUpdatingLiquidPolicy) { next in
            let apply: @MainActor () -> Void = { flxTask { await viewModel.setShareEgressPolicy(next ? .auto : .off) } }
            if next { viewModel.requestLocalNetworkActionFromUI(apply) } else { apply() }
        }.flxHelp(localeStore.ui(_Uk.help_share_egress))))
    return flxVL(14, cardRows).flxCard(palette, 16, 16)
}

/// Centered single-focus zero-device empty state for `DevicesView` (Phase 2):
/// eliminates empty left/right split desert; single solid-inverted primary CTA (`Scan QR to Pair`)
/// + light text link (`Enter Pairing Code`).
@MainActor @inline(never)
func DevicesZeroEmptyStateView(
    viewModel: AppViewModel,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    onOpenPair: @escaping (Bool) -> Void
) -> AnyView {
    var topBanners: [AnyView] = []
    if let err = viewModel.liquidError, !err.isEmpty {
        topBanners.append(
            flxH4(8, palette.dot(30), palette.t(err, _fs(24, 1, 21, 1)), flxSpacer(6), _flxPlainBtn(palette.ic("xmark", _fs(20, 2, 23)).flxFrame(width: 20, height: 20)) {
                    viewModel.liquidError = nil
                }).flxPadH(14).flxFrame(height: 36).craftElevatedCard(palette: palette, cornerRadius: 10)
        )
    }
    if viewModel.firewallDiagnosis?.status == .blocked || viewModel.showFirewallClearedBanner {
        topBanners.append(DevicesFirewallBannerCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
    }
    let centerGuide = flxVC3(14, palette.ic("laptopcomputer.and.iphone", _fs(40, 4, 22))
            .flxFrame(width: 48, height: 48)
            .flxBox(palette, 3, 5, 12), flxVC2(4, palette.u(localeStore, "devices.empty_title", _fs(32, 2, 21)), palette.u(localeStore, "devices.empty_hint", _fs(25, 0, 22))
                .flxTextAlign(.center).flxFlexFrame(maxWidth: 340)), flxVC3(10, palette.upb(localeStore, "devices.pair_scan_cta", "qrcode", _bf(32, 16, 25, false, false)) { onOpenPair(false) }, _flxPlainBtn(
                palette.u(localeStore, "devices.enter_code_btn", _fs(24, 1, 22))
                    .flxPadH(8).flxFrame(height: 24)
            ) { onOpenPair(true) }, palette.b(V1Copy.t(localeStore, "编辑本机设置"), "pencil", _bf(26, 12, 23, false, false)) {
                viewModel.openMeshDeviceEditModal(selfDevice: true)
            }).flxPad(.top, 2))
    .flxFill()

    if topBanners.isEmpty {
        return centerGuide.flxFillBg(palette.stage)
    }
    return flxV2(12, flxVL(10, topBanners).flxPad(.top, 38).flxPadH(24), centerGuide).flxFill().flxFillBg(palette.stage)
}

enum DevicesDisplayHelper {
    static func symbol(for hostname: String) -> String {
        let lower = _flxLow(hostname)
        if lower.contains("iphone") || lower.contains("phone") { return "iphone" }
        if lower.contains("ipad") || lower.contains("tablet") { return "ipad" }
        if lower.contains("apple tv") || lower.contains("appletv") || isTvHostname(lower) { return "tv" }
        if lower.contains("studio") || lower.contains("imac") || lower.contains("desktop") { return "desktopcomputer" }
        if lower.contains("router") { return "wifi.router" }
        return "laptopcomputer"
    }

    private static func isTvHostname(_ lower: String) -> Bool {
        var searchStart = lower.startIndex
        while let range = lower.range(of: "tv", range: searchStart..<lower.endIndex) {
            let before = range.lowerBound > lower.startIndex && isAsciiLowercase(lower[lower.index(before: range.lowerBound)])
            let after = range.upperBound < lower.endIndex && isAsciiLowercase(lower[range.upperBound])
            if !before || !after { return true }
            searchStart = range.upperBound
        }
        return false
    }

    private static func isAsciiLowercase(_ ch: Character) -> Bool {
        guard let v = ch.asciiValue else { return false }
        return v >= 97 && v <= 122
    }

    static func statusColor(_ device: UnifiedMeshDevice, palette: FlxCraftPalette) -> Color {
        guard device.isConnected else { return palette.textTertiary }
        if device.linkTruth.isVerified { return palette.statusGreen }
        return (device.linkTruth == .connecting || device.linkTruth == .pendingVerify || device.linkTruth == .degraded) ? palette.statusAmber : palette.textTertiary
    }

    @MainActor
    static func statusLabel(_ device: UnifiedMeshDevice, localeStore: GlobalLocaleStore) -> String {
        guard device.isConnected else { return localeStore.ui(_Uk.devices_disconnected) }
        if device.linkTruth.isVerified { return localeStore.ui(_Uk.devices_online) }
        return localeStore.ui(device.linkTruth == .offline ? "devices.offline" : "devices.connecting")
    }

    @MainActor
    static func subtitleLabel(_ device: UnifiedMeshDevice, localeStore: GlobalLocaleStore) -> String {
        device.isConnected ? pathLabel(device.linkTruth, localeStore: localeStore) : localeStore.ui(_Uk.devices_disconnected)
    }

    @MainActor
    static func pathLabel(_ truth: MeshLinkTruth, localeStore: GlobalLocaleStore) -> String {
        switch truth {
        case .directVerified: return localeStore.ui(_Uk.devices_path_direct)
        case .relayedVerified: return localeStore.ui(_Uk.devices_path_relayed)
        case .degraded: return localeStore.ui(_Uk.devices_path_degraded)
        case .offline: return localeStore.ui(_Uk.devices_offline)
        case .connecting, .pendingVerify: return localeStore.ui(_Uk.devices_path_pending)
        }
    }
}
