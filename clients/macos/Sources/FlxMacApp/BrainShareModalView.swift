// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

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
                    palette.t("\(localeStore.ui(_Uk.brain_share_action)) · \(ep?.displayName ?? localeStore.ui(_Uk.brain_nav_title))", _fs(30, 2, 21)).flxTrack(-0.2),
                    palette.u(localeStore, st.shareStep == 1 ? "brain.share.step1" : "brain.share.step2", _fs(23, 0, 22))
                ]),
                flxSpacer(),
                _flxPlainBtn(palette.ic("xmark", _fs(24, 1, 22)).flxFrame(width: 28, height: 28)) { viewModel.dismissBrainShareModal() }
            ])
        ]
        if let sync = st.syncStatus {
            parts.append(_bSurf(_bh(6, [
                palette.dot(28),
                palette.t(localeStore.ui(_Uk.brain_share_sync_summary, "devices", "\(sync.activeDevices)", "leases", "\(sync.activeLeases)"), _fs(22, 0, 22))
            ]).flxPad(10, 6).flxFillWLead(), palette, 8))
        }
        parts.append(st.shareStep == 1 ? step1Body(isCloud: isCloud, vm: viewModel, loc: localeStore, p: palette) : step2Body(isCloud: isCloud, vm: viewModel, loc: localeStore, p: palette))
        if let err = st.shareError, !err.isEmpty { parts.append(palette.t(err, _fs(22, 0, 30, 2))) }
        else if let note = st.shareNotice, !note.isEmpty { parts.append(palette.t(note, _fs(22, 0, 28, 2))) }
        let primaryTitle = localeStore.ui(st.shareStep == 1 ? "brain.share.next" : (st.shareTarget == .others ? "brain.share.generate_code" : "brain.share.confirm_sync"))
        parts.append(_bh(8, [
            flxSpacer(),
            palette.ub(localeStore, _Uk.add_cancel, nil, _bf(30, 14, 24, false, false)) { viewModel.dismissBrainShareModal() },
            palette.pb(primaryTitle, nil, _bf(30, 14, 24, false, st.isMutatingShare)) {
                if st.shareStep == 1 { viewModel.brainState.shareStep = 2; viewModel.brainState.notifyChange() }
                else { flxTask { await viewModel.issueBrainShareLease(target: st.shareTarget, ttlHours: BrainShareTarget.expiryHours(forIndex: st.shareExpiryIndex)) } }
            }
        ]))
        return flxZList(alignment: .center, [
            Color.black.opacity(palette.isDark ? 0.38 : 0.12).flxFill(),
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
                p.ic(item.1, _fs(28, 0, 21)).flxFrame(width: 22).flxPad(.top, 2),
                _bv(2, [p.u(loc, item.2, _fs(26, 1, 21)), p.u(loc, item.3, _fs(22, 0, 22, 2))]),
                flxSpacer(6)
            ]
            if sel { row.append(p.ic("checkmark", _fs(22, 2, 21)).flxPad(.top, 3)) }
            cards.append(_flxPlainBtn(flxHList(alignment: .top, spacing: 10, row).flxPad(12).flxFillWLead().craftBoxSurface(
                fill: sel ? p.rowSelectedFill : p.cardSecondary, border: sel ? p.textSecondary.opacity(0.5) : p.hairline, radius: 10, lineWidth: 0.5
            )) { vm.brainState.shareTarget = item.0; vm.brainState.notifyChange() })
        }
        return flxVC(8, cards)
    }

    @inline(never)
    private static func step2Body(isCloud: Bool, vm: AppViewModel, loc: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
        let st = vm.brainState
        var rows: [AnyView] = []
        if st.shareTarget == .others {
            rows.append(_bv(6, [
                p.u(loc, _Uk.brain_share_expiry, _fs(24, 1, 21)),
                flxSegmented(labels: [loc.ui(_Uk.brain_share_expiry_1h), loc.ui(_Uk.brain_share_expiry_6h), loc.ui(_Uk.brain_share_expiry_24h)], selected: st.shareExpiryIndex, palette: p, equalWidth: true) {
                    vm.brainState.shareExpiryIndex = $0; vm.brainState.notifyChange()
                }
            ]))
            rows.append(_bh(8, [p.u(loc, _Uk.brain_share_limit, _fs(24, 1, 21)), flxSpacer(), p.m(loc.ui(_Uk.brain_share_limit_value), _fs(24, 1, 22))]))
        } else if st.shareTarget == .wearables {
            rows.append(_bh(8, [
                brainInputField(loc.ui(_Uk.brain_share_wearable_id_placeholder), text: brainBind(vm, \.wearableDeviceIdInput), mono: true, height: 26, palette: p),
                brainInputField(loc.ui(_Uk.brain_share_parent_device_placeholder), text: brainBind(vm, \.wearableParentDeviceIdInput), mono: true, height: 26, palette: p)
            ]))
        }
        let descKey = st.shareTarget == .others ? (isCloud ? "brain.share.others.cloud" : "brain.share.others.local")
            : (st.shareTarget == .wearables ? "brain.share.wearables.desc" : (isCloud ? "brain.share.my_devices.cloud" : "brain.share.my_devices.local"))
        rows.append(p.u(loc, descKey, _fs(23, 0, 22, 2)))
        if let issued = st.lastIssuedLease {
            var passItems: [AnyView] = [
                p.m(issued.redactedCodePreview, _fs(24, 2, 21, 1)), flxSpacer(),
                p.ub(loc, _Uk.pair_copy, nil, _bf(24, 9, 24, false, false)) {
                    NSPasteboard.general.clearContents(); NSPasteboard.general.setString(issued.oneTimeToken, forType: .string)
                }
            ]
            if !issued.revoked {
                passItems.append(p.ubt(loc, _Uk.brain_share_revoke, nil, _bf(24, 9, 24, true, false)) { await vm.revokeBrainLease(issued.leaseId) })
            }
            rows.append(_bh(8, passItems).flxPad(10, 8).flxBox(p, 3, 5, 8))
        }
        rows.append(_bh(8, [
            brainInputField(loc.ui(_Uk.brain_share_lost_device_placeholder), text: brainBind(vm, \.lostDeviceIdInput), mono: true, height: 26, palette: p),
            p.ub(loc, _Uk.brain_share_remove_device, nil, _bf(26, 9, 24, true, _flxTrim(st.lostDeviceIdInput).isEmpty || st.isMutatingShare)) {
                let id = vm.brainState.lostDeviceIdInput; vm.brainState.lostDeviceIdInput = ""; vm.brainState.notifyChange()
                flxTask { await vm.revokeBrainDevice(id) }
            }
        ]))
        return brainBox(_bv(10, rows), p)
    }
}
#endif
