// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Zero-struct `@MainActor` builder for unified 2-step `Sync / Share` modal (`sovereign-brain-ui.md` §2.4).
@MainActor
enum FlxBrainShareUI {
    @inline(never)
    static func modalOverlay(viewModel: AppViewModel, localeStore: GlobalLocaleStore, palette: FlxCraftPalette) -> AnyView {
        let st = viewModel.brainState
        let ep = st.shareTargetEndpointId.flatMap { id in st.config.endpoints.first { $0.id == id } } ?? st.config.primaryEndpoint
        let isCloud = ep?.kind == .cloudApi
        var parts: [AnyView] = [
            _bh(8, [
                _bv(2, [
                    flxText("\(localeStore.ui("brain.share.action")) · \(ep?.displayName ?? localeStore.ui("brain.nav.title"))", 15, .semibold, palette.textPrimary).flxTrack(-0.2),
                    flxText(localeStore.ui(st.shareStep == 1 ? "brain.share.step1" : "brain.share.step2"), 11.5, .regular, palette.textSecondary)
                ]),
                flxSpacer(),
                _flxPlainBtn(flxIcon("xmark", 12, .medium, palette.textSecondary).flxFrame(width: 28, height: 28)) { viewModel.dismissBrainShareModal() }
            ])
        ]
        if let sync = st.syncStatus {
            parts.append(_bSurf(_bh(6, [
                CraftStatusDot(color: palette.statusGreen, size: 6),
                flxText(localeStore.ui("brain.share.sync_summary", params: ["devices": "\(sync.activeDevices)", "leases": "\(sync.activeLeases)"]), 11, .regular, palette.textSecondary)
            ]).flxPad(flxEdge(10, 6)).flxFlexFrame(maxWidth: .infinity, alignment: .leading), palette, 8))
        }
        parts.append(st.shareStep == 1 ? step1Body(isCloud: isCloud, vm: viewModel, loc: localeStore, p: palette) : step2Body(isCloud: isCloud, vm: viewModel, loc: localeStore, p: palette))
        if let err = st.shareError, !err.isEmpty { parts.append(flxText(err, 11, .regular, palette.statusRed).flxFixed(horizontal: false, vertical: true)) }
        else if let note = st.shareNotice, !note.isEmpty { parts.append(flxText(note, 11, .regular, palette.statusGreen).flxFixed(horizontal: false, vertical: true)) }
        let primaryTitle = localeStore.ui(st.shareStep == 1 ? "brain.share.next" : (st.shareTarget == .others ? "brain.share.generate_code" : "brain.share.confirm_sync"))
        parts.append(_bh(8, [
            flxSpacer(),
            CraftBorderedButton(title: localeStore.ui("add.cancel"), height: 30, horizontalPadding: 14, palette: palette) { viewModel.dismissBrainShareModal() },
            CraftPrimaryButton(title: primaryTitle, height: 30, horizontalPadding: 14, fontSize: 12, palette: palette, disabled: st.isMutatingShare) {
                if st.shareStep == 1 { viewModel.brainState.shareStep = 2; viewModel.brainState.notifyChange() }
                else { flxTask { await viewModel.issueBrainShareLease(target: st.shareTarget, ttlHours: BrainShareTarget.expiryHours(forIndex: st.shareExpiryIndex)) } }
            }
        ]))
        return flxZList(alignment: .center, [
            Color.black.opacity(palette.isDark ? 0.38 : 0.12).flxFlexFrame(maxWidth: .infinity, maxHeight: .infinity),
            _bv(14, parts).flxPad(20).flxFrame(width: 432).craftElevatedCard(palette: palette, cornerRadius: 16)
        ])
    }

    @inline(never)
    private static func step1Body(isCloud: Bool, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let items: [(BrainShareTarget, String, String, String)] = [
            (.myDevices, "laptopcomputer.and.iphone", "brain.share.my_devices", isCloud ? "brain.share.my_devices.cloud" : "brain.share.my_devices.local"),
            (.wearables, "applewatch", "brain.share.wearables", "brain.share.wearables.desc"),
            (.others, "person.2", "brain.share.others", isCloud ? "brain.share.others.cloud" : "brain.share.others.local")
        ]
        var cards: [AnyView] = []
        for item in items {
            let sel = vm.brainState.shareTarget == item.0
            var row: [AnyView] = [
                flxIcon(item.1, 14, .regular, p.textPrimary).flxFrame(width: 22).flxPad(.top, 2),
                _bv(2, [flxText(loc.ui(item.2), 13, .medium, p.textPrimary), flxText(loc.ui(item.3), 11, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true)]),
                flxSpacer(6)
            ]
            if sel { row.append(flxIcon("checkmark", 11, .semibold, p.textPrimary).flxPad(.top, 3)) }
            cards.append(_flxPlainBtn(flxHList(alignment: .top, spacing: 10, row).flxPad(12).flxFlexFrame(maxWidth: .infinity, alignment: .leading).craftBoxSurface(
                fill: sel ? p.rowSelectedFill : p.cardSecondary, border: sel ? p.textSecondary.opacity(0.5) : p.hairline, radius: 10, lineWidth: sel ? 1.0 : 0.5
            )) { vm.brainState.shareTarget = item.0; vm.brainState.notifyChange() })
        }
        return flxVList(spacing: 8, cards)
    }

    @inline(never)
    private static func step2Body(isCloud: Bool, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        var rows: [AnyView] = []
        if st.shareTarget == .others {
            rows.append(_bv(6, [
                flxText(loc.ui("brain.share.expiry"), 12, .medium, p.textPrimary),
                flxSegmented(labels: [loc.ui("brain.share.expiry_1h"), loc.ui("brain.share.expiry_6h"), loc.ui("brain.share.expiry_24h")], selected: st.shareExpiryIndex, palette: p, equalWidth: true) {
                    vm.brainState.shareExpiryIndex = $0; vm.brainState.notifyChange()
                }
            ]))
            rows.append(_bh(8, [flxText(loc.ui("brain.share.limit"), 12, .medium, p.textPrimary), flxSpacer(), flxText(loc.ui("brain.share.limit_value"), 12, .medium, p.textSecondary, .monospaced)]))
        } else if st.shareTarget == .wearables {
            rows.append(_bh(8, [
                brainInputField(loc.ui("brain.share.wearable_id_placeholder"), text: brainBind(vm, \.wearableDeviceIdInput), mono: true, height: 26, palette: p),
                brainInputField(loc.ui("brain.share.parent_device_placeholder"), text: brainBind(vm, \.wearableParentDeviceIdInput), mono: true, height: 26, palette: p)
            ]))
        }
        let descKey = st.shareTarget == .others ? (isCloud ? "brain.share.others.cloud" : "brain.share.others.local")
            : (st.shareTarget == .wearables ? "brain.share.wearables.desc" : (isCloud ? "brain.share.my_devices.cloud" : "brain.share.my_devices.local"))
        rows.append(flxText(loc.ui(descKey), 11.5, .regular, p.textSecondary).flxFixed(horizontal: false, vertical: true))
        if let issued = st.lastIssuedLease {
            var passItems: [AnyView] = [
                flxText(issued.redactedCodePreview, 12, .semibold, p.textPrimary, .monospaced).flxLineLimit(1), flxSpacer(),
                CraftBorderedButton(title: loc.ui("pair.copy"), height: 24, horizontalPadding: 9, palette: p) {
                    NSPasteboard.general.clearContents(); NSPasteboard.general.setString(issued.oneTimeToken, forType: .string)
                }
            ]
            if !issued.revoked {
                passItems.append(CraftBorderedButton(title: loc.ui("brain.share.revoke"), destructive: true, height: 24, horizontalPadding: 9, palette: p) {
                    flxTask { await vm.revokeBrainLease(issued.leaseId) }
                })
            }
            rows.append(_bh(8, passItems).flxPad(flxEdge(10, 8)).craftBoxSurface(fill: p.cardSurface, border: p.cardBorder, radius: 8, lineWidth: 0.5))
        }
        rows.append(_bh(8, [
            brainInputField(loc.ui("brain.share.lost_device_placeholder"), text: brainBind(vm, \.lostDeviceIdInput), mono: true, height: 26, palette: p),
            CraftBorderedButton(title: loc.ui("brain.share.remove_device"), destructive: true, height: 26, horizontalPadding: 9, palette: p, disabled: st.lostDeviceIdInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || st.isMutatingShare) {
                let id = vm.brainState.lostDeviceIdInput; vm.brainState.lostDeviceIdInput = ""; vm.brainState.notifyChange()
                flxTask { await vm.revokeBrainDevice(id) }
            }
        ]))
        return brainBox(_bv(10, rows), p)
    }
}
