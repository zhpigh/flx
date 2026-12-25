// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 Mesh Device Edit Modal (`本机设置` / `编辑设备`):
/// - Supports editing BOTH self device (`本机`) AND paired peer devices
/// - Includes `所属局域网与各网专属 IP` + `网络共享与隐私`
///   (`允许已组网设备借道上网（出口节点）`, `共享所在物理内网` + CIDR, `隐身模式` on self device)
/// - Wired to `mesh.device_update` / `mesh.subnet_set`
@MainActor @inline(never)
func V1DeviceEditModalView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let draft = viewModel.v1State.deviceEditDraft
    let nameBind = Binding<String>(
        get: { viewModel.v1State.deviceEditDraft.name },
        set: { viewModel.v1State.deviceEditDraft.name = $0; viewModel.v1State.notifyChange() }
    )
    let subnetBind = Binding<String>(
        get: { viewModel.v1State.deviceEditDraft.subnetRoutes },
        set: { viewModel.v1State.deviceEditDraft.subnetRoutes = $0; viewModel.v1State.notifyChange() }
    )

    let defaultLan = V1Copy.t(localeStore, "默认局域网")
    let circles: [(id: String, label: String)] = viewModel.wave3031.circles.isEmpty
        ? [("personal", defaultLan)]
        : viewModel.wave3031.circles.map { ($0.circleId, $0.isPersonal ? defaultLan : $0.displayName) }

    var lanRows: [AnyView] = []
    for (idx, c) in circles.enumerated() {
        if idx > 0 { lanRows.append(p.div()) }
        let inLan = draft.circles.contains(c.id)
        let ipBind = Binding<String>(
            get: { viewModel.v1State.deviceEditDraft.lanIps[c.id] ?? "100.64.1.\(idx + 1)" },
            set: { viewModel.v1State.deviceEditDraft.lanIps[c.id] = $0; viewModel.v1State.notifyChange() }
        )
        lanRows.append(
            flxH3(8,
                _flxPlainBtn(flxH2(7,
                    p.ic(inLan ? "checkmark.square.fill" : "square", _fs(24, 1, inLan ? 25 : 23)),
                    p.t(c.label, _fs(24, 0, 21, 1))
                )) {
                    if inLan {
                        if viewModel.v1State.deviceEditDraft.circles.count > 1 {
                            viewModel.v1State.deviceEditDraft.circles.removeAll { $0 == c.id }
                        }
                    } else {
                        viewModel.v1State.deviceEditDraft.circles.append(c.id)
                    }
                    viewModel.v1State.notifyChange()
                },
                flxSpacer(6),
                flxTextField("100.64.1.1", text: ipBind, size: 11.5, color: p.textPrimary)
                    .flxPad(8, 5).flxFrame(width: 122).flxBox(p, 9, 5, 6).ltrTechnicalField()
            ).flxPad(11, 8)
        )
    }

    var privacyRows: [AnyView] = [
        flxH3(10,
            flxV2(2,
                p.t(V1Copy.t(localeStore, "允许已组网设备借道上网（出口节点）"), _fs(24, 1, 21)),
                p.t(V1Copy.t(localeStore, "已配对的手机、电脑等 flx 设备，出门在外也能经此设备访问外网"), _fs(21, 0, 23, 2))
            ).flxFillWLead(),
            flxSpacer(4),
            CraftToggleSwitch(isOn: draft.allowExitNode, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: V1Copy.t(localeStore, "允许已组网设备借道上网（出口节点）")) { next in
                viewModel.v1State.deviceEditDraft.allowExitNode = next; viewModel.v1State.notifyChange()
            }
        ).flxPad(12, 10),
        p.div(),
        flxV2(8,
            flxH3(10,
                flxV2(2,
                    p.t(V1Copy.t(localeStore, "共享所在物理内网"), _fs(24, 1, 21)),
                    p.t(V1Copy.t(localeStore, "出门也能访问此设备旁边的路由器、NAS 或打印机"), _fs(21, 0, 23, 2))
                ).flxFillWLead(),
                flxSpacer(4),
                CraftToggleSwitch(isOn: draft.subnetEnabled, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: V1Copy.t(localeStore, "共享所在物理内网")) { next in
                    viewModel.v1State.deviceEditDraft.subnetEnabled = next; viewModel.v1State.notifyChange()
                }
            ),
            draft.subnetEnabled
                ? flxTextField(V1Copy.t(localeStore, "例如：192.168.1.0/24（多个网段用逗号分隔）"), text: subnetBind, size: 11.5, color: p.textPrimary)
                    .flxPad(9, 6).flxBox(p, 9, 5, 6).ltrTechnicalField()
                : AnyView(EmptyView())
        ).flxPad(12, 10)
    ]

    if draft.isSelf {
        privacyRows.append(p.div())
        privacyRows.append(
            flxH3(10,
                flxV2(2,
                    p.t(V1Copy.t(localeStore, "隐身模式"), _fs(24, 1, 21)),
                    p.t(V1Copy.t(localeStore, "本机仍可正常连接其他设备，但拒绝其他设备主动访问本机"), _fs(21, 0, 23, 2))
                ).flxFillWLead(),
                flxSpacer(4),
                CraftToggleSwitch(isOn: draft.shieldsUp, activeColor: p.accent, palette: p, compact: true, accessibilityLabel: V1Copy.t(localeStore, "隐身模式")) { next in
                    viewModel.v1State.deviceEditDraft.shieldsUp = next; viewModel.v1State.notifyChange()
                }
            ).flxPad(12, 10)
        )
    }

    var footerItems: [AnyView] = []
    if !draft.isSelf {
        footerItems.append(p.bt(V1Copy.t(localeStore, "删除"), nil, _bf(30, 12, 24, true, false)) {
            guard CraftConfirmDialog.confirmDestructive(
                title: V1Copy.t(localeStore, "确认删除设备"),
                message: localeStore.ui(_Uk.devices_forget_confirm_body, "device", draft.name),
                confirmTitle: localeStore.ui(_Uk.devices_forget_confirm_btn),
                cancelTitle: localeStore.ui(_Uk.add_cancel)
            ) else { return }
            _ = await viewModel.forgetTrustedPeer(peerId: draft.deviceId)
            viewModel.v1State.isDeviceEditSheetPresented = false; viewModel.v1State.notifyChange()
        })
    }
    footerItems.append(flxSpacer())
    footerItems.append(p.b(V1Copy.t(localeStore, "取消"), nil, _bf(30, 14, 24, false, false)) {
        viewModel.v1State.isDeviceEditSheetPresented = false; viewModel.v1State.notifyChange()
    })
    footerItems.append(p.pbt(V1Copy.t(localeStore, "保存"), nil, _bf(30, 16, 24, false, _flxTrim(draft.name).isEmpty)) {
        _ = await viewModel.saveMeshDeviceEditModal()
    })

    return flxVL(12, [
        flxSp2(8, p.t(V1Copy.t(localeStore, draft.isSelf ? "本机设置" : "编辑设备"), _fs(30, 2, 21)), _flxPlainBtn(p.ic("xmark", _fs(22, 1, 22)).flxFrame(width: 26, height: 26)) {
            viewModel.v1State.isDeviceEditSheetPresented = false; viewModel.v1State.notifyChange()
        }),
        flxV2(5, p.t(V1Copy.t(localeStore, "设备名称"), _fs(22, 1, 22)), flxTextField(V1Copy.t(localeStore, "例如：MacBook Pro"), text: nameBind, color: p.textPrimary).flxPad(10, 7).flxBox(p, 9, 5, 7)),
        flxV2(5, p.t(V1Copy.t(localeStore, "所属局域网与各网专属 IP"), _fs(22, 1, 22)), flxVL(0, lanRows).craftElevatedCard(palette: p, cornerRadius: 9)),
        flxV2(5, p.t(V1Copy.t(localeStore, "网络共享与隐私"), _fs(22, 1, 22)), flxVL(0, privacyRows).craftElevatedCard(palette: p, cornerRadius: 9)),
        flxHL(8, footerItems)
    ])
    .flxPad(20).flxFrame(width: 476).flxFillBg(p.stage)
    .preferredColorScheme(themeController.preference.preferredColorScheme).flxAny()
}
