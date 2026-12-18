// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Gentle, zero-noise macOS firewall diagnostic banner shown at the top of `DevicesView`
/// ONLY when `firewall.diagnose` reports `.blocked` (or briefly green after recheck passes).
@MainActor @inline(never)
func DevicesFirewallBannerCard(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    if viewModel.showFirewallClearedBanner {
        return flxHList(spacing: 8, [
            CraftStatusDot(color: palette.statusGreen, size: 6.5),
            flxText(localeStore.ui("fw.cleared_title"), 12.5, .medium, palette.statusGreen),
            flxSpacer(4)
        ]).flxPad(flxEdge(14, 11)).craftElevatedCard(palette: palette, cornerRadius: 12)
    }
    guard let diag = viewModel.firewallDiagnosis, diag.status == .blocked else { return AnyView(EmptyView()) }
    var rows: [AnyView] = [
        flxHList(alignment: .center, spacing: 8, [
            CraftStatusDot(color: palette.statusAmber, size: 6.5),
            flxText(localeStore.ui("fw.blocked_title"), 13, .semibold, palette.textPrimary),
            flxSpacer(8)
        ])
    ]
    if !diag.summary.isEmpty {
        rows.append(flxText(diag.summary, 11.5, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true))
    }
    if !diag.guidanceSteps.isEmpty {
        rows.append(flxVList(alignment: .leading, spacing: 4, diag.guidanceSteps.map { step in
            flxHList(alignment: .top, spacing: 6, [
                flxText("\(step.step).", 11, .semibold, palette.textTertiary, .monospaced).flxFrame(width: 14, alignment: .trailing).ltrTechnicalField(),
                flxText(step.text, 11.5, .regular, palette.textSecondary).flxFixed(horizontal: false, vertical: true)
            ])
        }))
    }
    var btns: [AnyView] = []
    if let rawLink = diag.settingsDeepLink, FlxPermissionDeepLink.isAllowed(rawLink) {
        btns.append(CraftBorderedButton(title: localeStore.ui("fw.open_settings"), systemImage: "gearshape", height: 28, horizontalPadding: 10, palette: palette) {
            _ = viewModel.permissionCenter.openValidatedDeepLink(rawLink)
        })
    }
    btns.append(CraftBorderedButton(
        title: localeStore.ui(viewModel.isRecheckingFirewall ? "fw.rechecking" : "fw.recheck"),
        systemImage: "arrow.clockwise", height: 28, horizontalPadding: 10, palette: palette, disabled: viewModel.isRecheckingFirewall
    ) { flxTask { _ = await viewModel.recheckFirewall() } })
    btns.append(flxSpacer())
    rows.append(flxHList(spacing: 8, btns))
    return flxVList(alignment: .leading, spacing: 10, rows).flxPad(14).craftElevatedCard(palette: palette, cornerRadius: 12)
}

/// First-time pairing approval card shown on `DevicesView` when incoming requests await human consent.
@MainActor @inline(never)
func DevicesPendingApprovalsCard(viewModel: AppViewModel, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    guard !viewModel.pendingPairRequests.isEmpty else { return AnyView(EmptyView()) }
    var rows: [AnyView] = []
    for (idx, req) in viewModel.pendingPairRequests.enumerated() {
        if idx > 0 { rows.append(flxDivider(palette.hairline)) }
        rows.append(flxHList(alignment: .center, spacing: 10, [
            flxVList(alignment: .leading, spacing: 2, [
                flxText(req.deviceName, 13, .medium, palette.textPrimary).flxLineLimit(1),
                flxText(String(req.pubkeyFingerprint.prefix(20)), 10.5, .regular, palette.textTertiary, .monospaced).flxLineLimit(1).ltrTechnicalField()
            ]),
            flxSpacer(8),
            CraftBorderedButton(title: localeStore.ui("devices.reject"), height: 26, horizontalPadding: 10, palette: palette, disabled: viewModel.isMutatingPeerLifecycle) {
                flxTask { await viewModel.rejectPairRequest(req) }
            },
            CraftPrimaryButton(title: localeStore.ui("devices.approve_trust"), height: 26, horizontalPadding: 10, fontSize: 11.5, palette: palette, disabled: viewModel.isMutatingPeerLifecycle) {
                flxTask { _ = await viewModel.approvePairRequest(req) }
            }
        ]).flxPad(.vertical, 8))
    }
    return flxVList(alignment: .leading, spacing: 10, [
        flxHList(spacing: 6, [
            CraftStatusDot(color: palette.statusAmber, size: 6),
            flxText(localeStore.ui("devices.pending_title"), 13, .semibold, palette.textPrimary),
            flxText("\(viewModel.pendingPairRequests.count)", 11, .semibold, palette.statusAmber, .monospaced)
                .flxPad(.horizontal, 6).flxFrame(height: 18).craftCapsuleBg(palette.badgeFill).ltrTechnicalField(),
            flxSpacer()
        ]),
        flxVList(spacing: 0, rows)
    ]).flxPad(14).craftElevatedCard(palette: palette, cornerRadius: 12)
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
            flxText(DevicesDisplayHelper.statusLabel(device, localeStore: localeStore), 12, .regular, palette.textSecondary).flxLineLimit(1).flxFixed(horizontal: true, vertical: false),
            flxText("·", 12, .regular, palette.textTertiary)
        ]
        if device.isConnected {
            meta.append(
                flxNumericText(viewModel.meshDevicePathSummary(for: device), 12, .regular, palette.textSecondary)
                    .flxLineLimit(1).flxFixed(horizontal: true, vertical: false).ltrTechnicalField()
            )
        } else {
            meta.append(flxText(localeStore.ui("devices.trust_retained"), 12, .regular, palette.textSecondary).flxLineLimit(1).flxFixed(horizontal: true, vertical: false))
        }
        deviceHeaderInfo = flxVList(alignment: .leading, spacing: 4, [
            flxHList(spacing: 8, [
                flxText(device.name, 20, .semibold, palette.textPrimary).flxTrack(-0.35).flxLineLimit(1).flxFixed(horizontal: true, vertical: false),
                CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 6)
            ]),
            flxHList(spacing: 7, meta).flxFixed(horizontal: true, vertical: false)
        ])
    } else {
        deviceHeaderInfo = flxVList(alignment: .leading, spacing: 4, [
            flxText(localeStore.ui("devices.title"), 19, .semibold, palette.textPrimary).flxTrack(-0.3).flxLineLimit(1).flxFixed(horizontal: true, vertical: false),
            flxText(localeStore.ui("devices.empty_hint"), 12, .regular, palette.textSecondary).flxLineLimit(1)
        ])
    }

    var btns: [AnyView] = []
    if let device = selectedDevice {
        if device.isConnected {
            btns.append(CraftBorderedButton(title: localeStore.ui("devices.disconnect"), systemImage: "bolt.slash", height: 28, horizontalPadding: 12, palette: palette, disabled: viewModel.isMutatingPeerLifecycle) {
                flxTask { _ = await viewModel.disconnectTrustedPeer(peerId: device.id) }
            })
        } else {
            btns.append(CraftPrimaryButton(title: localeStore.ui("devices.reconnect"), systemImage: "arrow.triangle.2.circlepath", height: 28, horizontalPadding: 12, fontSize: 12, palette: palette, disabled: viewModel.isMutatingPeerLifecycle) {
                flxTask { _ = await viewModel.reconnectTrustedPeer(peerId: device.id) }
            })
        }
        btns.append(CraftBorderedButton(title: localeStore.ui("devices.enter_code_btn"), systemImage: "keyboard", height: 28, horizontalPadding: 12, palette: palette) { onOpenPair(true) })
        btns.append(CraftBorderedButton(title: localeStore.ui("devices.pair_btn"), systemImage: "qrcode", height: 28, horizontalPadding: 12, palette: palette) { onOpenPair(false) })
    } else {
        btns.append(CraftBorderedButton(title: localeStore.ui("devices.enter_code_btn"), systemImage: "keyboard", height: 30, horizontalPadding: 12, palette: palette) { onOpenPair(true) })
        btns.append(CraftPrimaryButton(title: localeStore.ui("devices.pair_my_device_cta"), systemImage: "qrcode", height: 30, horizontalPadding: 12, fontSize: 12, palette: palette) { onOpenPair(false) })
    }
    let deviceActionButtons = flxHList(spacing: 6, btns).flxFixed(horizontal: true, vertical: false)

    var cardRows: [AnyView] = [
        AnyView(ViewThatFits(in: .horizontal) {
            flxHList(alignment: .center, spacing: 10, [deviceHeaderInfo, flxSpacer(8), deviceActionButtons])
            flxVList(alignment: .leading, spacing: 10, [deviceHeaderInfo, deviceActionButtons])
        })
    ]
    if let device = selectedDevice {
        cardRows.append(flxDivider(palette.hairline))
        cardRows.append(flxVList(alignment: .leading, spacing: 8, [
            flxHList(alignment: .center, spacing: 8, [
                flxText(localeStore.ui("devices.realtime_path_label"), 12, .regular, palette.textSecondary).flxLineLimit(1),
                flxSpacer(8),
                CraftStatusDot(color: DevicesDisplayHelper.statusColor(device, palette: palette), size: 5.5),
                flxNumericText(viewModel.meshDevicePathSummary(for: device), 12, .medium, palette.textPrimary)
                    .flxLineLimit(1).ltrTechnicalField()
            ]),
            flxHList(alignment: .center, spacing: 8, [
                flxText(localeStore.ui("devices.circle_egress_label"), 12, .regular, palette.textSecondary).flxLineLimit(1),
                flxSpacer(8),
                flxText(viewModel.meshCircleEgressSummary(), 12, .medium, shareEnabled || viewModel.activeSelectedCircle?.isVpnShareEnabled == true ? palette.textPrimary : palette.textSecondary)
                    .flxLineLimit(1, trunc: .tail)
            ])
        ]))
    }
    cardRows.append(flxDivider(palette.hairline))
    cardRows.append(flxHList(alignment: .center, spacing: 12, [
        flxVList(alignment: .leading, spacing: 2, [
            flxText(localeStore.ui("devices.share_toggle"), 13, .medium, palette.textPrimary),
            flxText(localeStore.ui("devices.share_hint"), 11.5, .regular, palette.textSecondary)
        ]),
        flxSpacer(8),
        CraftToggleSwitch(isOn: shareEnabled, activeColor: palette.accent, palette: palette, disabled: viewModel.isUpdatingLiquidPolicy) { next in
            let apply: @MainActor () -> Void = { flxTask { await viewModel.setShareEgressPolicy(next ? .auto : .off) } }
            if next { viewModel.requestLocalNetworkActionFromUI(apply) } else { apply() }
        }.flxHelp(localeStore.ui("help.share_egress"))
    ]))
    return flxVList(alignment: .leading, spacing: 14, cardRows).flxPad(16).craftElevatedCard(palette: palette, cornerRadius: 12)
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
            flxHList(spacing: 8, [
                CraftStatusDot(color: palette.statusRed, size: 6),
                flxText(err, 12, .medium, palette.textPrimary).flxLineLimit(1),
                flxSpacer(6),
                _flxPlainBtn(flxIcon("xmark", 10, .semibold, palette.textTertiary).flxFrame(width: 20, height: 20)) {
                    viewModel.liquidError = nil
                }
            ]).flxPad(.horizontal, 14).flxFrame(height: 36).craftElevatedCard(palette: palette, cornerRadius: 10)
        )
    }
    if viewModel.firewallDiagnosis?.status == .blocked || viewModel.showFirewallClearedBanner {
        topBanners.append(DevicesFirewallBannerCard(viewModel: viewModel, palette: palette, localeStore: localeStore))
    }
    let centerGuide = flxVList(spacing: 14, [
        flxIcon("laptopcomputer.and.iphone", 20, .light, palette.textSecondary)
            .flxFrame(width: 48, height: 48)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 12),
        flxVList(spacing: 4, [
            flxText(localeStore.ui("devices.empty_title"), 16, .semibold, palette.textPrimary),
            flxText(localeStore.ui("devices.empty_hint"), 12.5, .regular, palette.textSecondary)
                .flxTextAlign(.center).flxFlexFrame(maxWidth: 340)
        ]),
        flxVList(spacing: 10, [
            CraftPrimaryButton(
                title: localeStore.ui("devices.pair_scan_cta"),
                systemImage: "qrcode",
                height: 32,
                horizontalPadding: 16,
                fontSize: 12.5,
                palette: palette
            ) { onOpenPair(false) },
            _flxPlainBtn(
                flxText(localeStore.ui("devices.enter_code_btn"), 12, .medium, palette.textSecondary)
                    .flxPad(.horizontal, 8).flxFrame(height: 24)
            ) { onOpenPair(true) }
        ]).flxPad(.top, 2)
    ])
    .flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity)

    if topBanners.isEmpty {
        return centerGuide.flxFillBg(palette.stage)
    }
    return flxVList(alignment: .leading, spacing: 12, [
        flxVList(alignment: .leading, spacing: 10, topBanners).flxPad(.top, 38).flxPad(.horizontal, 24),
        centerGuide
    ]).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity).flxFillBg(palette.stage)
}

enum DevicesDisplayHelper {
    static func symbol(for hostname: String) -> String {
        let lower = hostname.lowercased()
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
        guard device.isConnected else { return localeStore.ui("devices.disconnected") }
        if device.linkTruth.isVerified { return localeStore.ui("devices.online") }
        return localeStore.ui(device.linkTruth == .offline ? "devices.offline" : "devices.connecting")
    }

    @MainActor
    static func subtitleLabel(_ device: UnifiedMeshDevice, localeStore: GlobalLocaleStore) -> String {
        device.isConnected ? pathLabel(device.linkTruth, localeStore: localeStore) : localeStore.ui("devices.disconnected")
    }

    @MainActor
    static func pathLabel(_ truth: MeshLinkTruth, localeStore: GlobalLocaleStore) -> String {
        switch truth {
        case .directVerified: return localeStore.ui("devices.path_direct")
        case .relayedVerified: return localeStore.ui("devices.path_relayed")
        case .degraded: return localeStore.ui("devices.path_degraded")
        case .offline: return localeStore.ui("devices.offline")
        case .connecting, .pendingVerify: return localeStore.ui("devices.path_pending")
        }
    }
}
