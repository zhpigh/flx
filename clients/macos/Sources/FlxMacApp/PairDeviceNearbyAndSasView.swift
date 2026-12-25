// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Shared bottom `附近的设备` list + in-modal 6-digit SAS waiting & incoming request views.
@MainActor
extension PairDeviceTabsUI {
    @inline(never)
    static func nearbySection(
        viewModel: AppViewModel,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore,
        onOpenHelp: @escaping () -> Void,
        onSelectPeer: @escaping (DiscoveredNearbyDevice) -> Void,
        onOpenIncoming: @escaping (PendingPairRequest) -> Void
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let scanning = viewModel.isScanningNearby
        let header = flxH3(8,
            p.t(L(scanning ? "正在扫描附近的设备…" : "附近的设备"), _fs(22, 1, 22)),
            flxSpacer(4),
            flxH2(6,
                _flxPlainBtn(p.t(L("连接帮助"), _fs(21, 0, 22)).flxPadH(6).flxFrame(height: 22), action: onOpenHelp),
                _flxPlainTask(
                    flxH2(4,
                        scanning ? V1SharedUI.monochromeSpinner(size: 10.5, color: p.textSecondary) : flxActionIcon(.refresh, size: 11.5, color: p.textSecondary),
                        p.t(L("刷新"), _fs(21, 0, 22))
                    ).flxPadH(6).flxFrame(height: 22)
                ) {
                    await viewModel.discoverNearbyDevices()
                    await viewModel.fetchPendingPairRequests()
                }.flxDisabled(scanning)
            )
        )

        var rows: [AnyView] = []
        for req in viewModel.pendingPairRequests {
            if !rows.isEmpty { rows.append(p.div()) }
            rows.append(flxH3(8,
                pairIconTile(FlxActionIconKind.forDeviceSymbol(req.deviceName), p.statusGreen, 24, p),
                flxV2(1, p.t(req.deviceName, _fs(23, 1, 21, 1)), p.t(L("收到加入请求") + (req.sasCode.map { " · \($0)" } ?? ""), _fs(20, 0, 28, 1))).flxFillWLead(),
                p.pb(L("查看"), nil, _bf(24, 9, 21, false, false)) { onOpenIncoming(req) }
            ).flxPad(11, 7))
        }
        for dev in viewModel.nearbyDevices {
            if !rows.isEmpty { rows.append(p.div()) }
            let osLabel = dev.osType.isEmpty ? "LAN" : dev.osType.uppercased()
            let sub = dev.trusted ? "\(osLabel) · \(L("已信任免确认"))" : "\(osLabel) · \(L("同局域网 flx")) · \(dev.sourceIp)"
            rows.append(flxH3(8,
                pairIconTile(FlxActionIconKind.forDeviceSymbol(dev.osType + " " + dev.deviceName), p.textSecondary, 24, p),
                flxV2(1, p.t(dev.deviceName, _fs(23, 1, 21, 1)), p.t(sub, _fs(20, 0, 23, 1))).flxFillWLead(),
                p.b(L(dev.trusted ? "直连" : "连接"), nil, _bf(24, 9, 21, false, false)) { onSelectPeer(dev) }
            ).flxPad(11, 7))
        }

        let listCard: AnyView = rows.isEmpty
            ? flxH2(8,
                scanning ? V1SharedUI.monochromeSpinner(size: 12, color: p.textSecondary) : flxActionIcon(.subnet, size: 13, color: p.textTertiary),
                p.t(L(scanning ? "正在扫描附近的设备…" : "暂未发现同局域网设备"), _fs(22, 0, 23))
            ).flxFillWLead().flxPad(12, 12).craftElevatedCard(palette: p, cornerRadius: 9)
            : flxScroll(.vertical, indicators: false, flxVL(0, rows)).flxFlexFrame(maxHeight: 152).flxClip().craftElevatedCard(palette: p, cornerRadius: 9)

        return flxVL(6, [p.div(), header.flxPad(.top, 2), listCard, p.t(L("同一 Wi-Fi 或局域网中的 flx 设备会自动显示在此"), _fs(21, 0, 23, 2))])
    }

    @inline(never)
    static func sasWaitingBody(
        deviceName: String,
        sasCode: String,
        flags: Int,
        lanName: String,
        lanCidr: String,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        let trusted = (flags & 1) != 0, rejected = (flags & 2) != 0, timedOut = (flags & 4) != 0
        if trusted || rejected || timedOut {
            let badge: AnyView = trusted
                ? V1SharedUI.monochromeSpinner(size: 22, lineWidth: 2, color: p.textPrimary)
                : flxActionIcon(rejected ? .closeX : .alertCircle, size: 18, color: rejected ? p.statusRed : p.statusAmber)
                    .flxFrame(width: 40, height: 40).craftBg((rejected ? p.statusRed : p.statusAmber).opacity(0.15), radius: 20)
            let title = trusted ? V1Copy.f(localeStore, "正在免确认直连「{0}」…", deviceName) : L(rejected ? "对方已拒绝本次配对" : "对方暂未响应（等待超时）")
            let sub = trusted ? L("已匹配本地端到端信任密钥，无需对方再次点击允许。") : deviceName
            return flxVC3(10, badge, p.t(title, _fs(27, 2, 21)), p.t(sub, _fs(23, 0, 22, 3)).flxTextAlign(.center))
                .flxFlexFrame(maxWidth: .infinity).flxPad(12, 22)
        }
        return flxVC3(12,
            flxH2(8, V1SharedUI.monochromeSpinner(size: 13, color: p.textSecondary), p.t(V1Copy.f(localeStore, "等待「{0}」确认…", deviceName), _fs(27, 2, 21))),
            flxVC3(5,
                p.t(L("6 位安全核对码"), _fs(21, 0, 23)),
                p.m(sasCode, _fs(48, 2, 21)).flxTrack(3.5).ltrTechnicalField(),
                p.t(L("请确认对方屏幕显示一致的数字并点击「允许」"), _fs(22, 0, 22, 2)).flxTextAlign(.center)
            ).flxFlexFrame(maxWidth: .infinity).flxPad(14, 14).craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 10, lineWidth: 0.5),
            flxV2(5,
                flxSp2(6, p.t(L("端到端加密直连 · 零中继托管"), _fs(21, 0, 23)), p.t(L("首次配对后重连免确认"), _fs(20, 0, 22)).flxPadH(6).flxFrame(height: 18).flxBg(p, 10, 4)),
                p.t("\(lanName) (\(lanCidr))", _fs(22, 0, 22)).ltrTechnicalField()
            ).flxFillWLead().flxPad(12, 10).craftElevatedCard(palette: p, cornerRadius: 10)
        ).flxFlexFrame(maxWidth: .infinity).flxPad(.vertical, 8)
    }

    @inline(never)
    static func incomingRequestBody(
        request: PendingPairRequest,
        lanName: String,
        allowSubnet: Bool,
        allowExit: Bool,
        onToggleSubnet: @escaping (Bool) -> Void,
        onToggleExit: @escaping (Bool) -> Void,
        palette p: FlxCraftPalette,
        localeStore: GlobalLocaleStore
    ) -> AnyView {
        let L: (String) -> String = { V1Copy.t(localeStore, $0) }
        return flxV3(10,
            flxH3(10,
                pairIconTile(FlxActionIconKind.forDeviceSymbol(request.deviceName), p.textSecondary, 30, p),
                flxV2(1, p.t(request.deviceName, _fs(25, 2, 21, 1)), p.t("\(request.pubkeyFingerprint.prefix(12)) · \(lanName)", _fs(21, 0, 23, 1))).flxFillWLead(),
                p.t(L("端到端加密"), _fs(20, 1, 28)).flxPadH(7).flxFrame(height: 20).flxBg(p, 10, 5)
            ).flxPad(12, 10).craftElevatedCard(palette: p, cornerRadius: 10),
            flxVC2(5,
                p.t(L("请与对方屏幕核对 6 位安全核对码"), _fs(21, 0, 23)),
                p.m(request.sasCode ?? "482 917", _fs(44, 2, 21)).flxTrack(3.5).ltrTechnicalField()
            ).flxFlexFrame(maxWidth: .infinity).flxPad(14, 12).craftBoxSurface(fill: p.inputFill, border: p.cardBorder, radius: 10, lineWidth: 0.5),
            flxVL(0, [
                flxSp2(8, p.t(L("允许访问本机开放的局域网子网"), _fs(24, 0, 21)), CraftToggleSwitch(isOn: allowSubnet, activeColor: p.accent, palette: p, compact: true, onToggle: onToggleSubnet)).flxPad(12, 9),
                p.div(),
                flxSp2(8, p.t(L("允许将本机作为代理出口节点"), _fs(24, 0, 21)), CraftToggleSwitch(isOn: allowExit, activeColor: p.accent, palette: p, compact: true, onToggle: onToggleExit)).flxPad(12, 9)
            ]).flxClip().craftElevatedCard(palette: p, cornerRadius: 10)
        )
    }
}
