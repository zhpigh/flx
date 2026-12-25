// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// V1 `分流规则库管理` modal:
/// - Built-in GeoSite/GeoIP version, `立即更新`, auto-update (`每天 | 每周 | 手动`), custom source URL + `恢复默认`
/// - Remote Rule-Sets CRUD calling `ruleset.{list,upsert,remove,refresh}`
@MainActor @inline(never)
func V1RuleDbModalView(
    viewModel: AppViewModel,
    themeController: ThemeController,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let p = FlxCraftPalette.resolve(themeController.resolvedTheme)
    let defaultUrl = "https://rules.flx.dev/geosite-geoip.dat"
    let autoOpts = ["daily", "weekly", "manual"]

    return _flxBagState { bag in
        let addOpen = (bag.wrappedValue.i & 1) != 0
        let draftName = Binding<String>(get: { bag.wrappedValue.s0 }, set: { bag.wrappedValue.s0 = $0 })
        let draftUrl = Binding<String>(get: { bag.wrappedValue.s1 }, set: { bag.wrappedValue.s1 = $0 })
        let geoUrlBind = Binding<String>(
            get: { viewModel.v1State.geoSourceUrl },
            set: { viewModel.v1State.geoSourceUrl = $0; viewModel.v1State.notifyChange() }
        )
        let rSets = viewModel.v1State.remoteRuleSets

        let geoCard = flxVL(0, [
            flxH3(8,
                flxV2(2,
                    flxH2(6, p.t(V1Copy.t(localeStore, "当前版本"), _fs(24, 1, 21)), p.m(viewModel.v1State.geoVersion, _fs(22, 0, 23, 4))),
                    p.t(V1Copy.t(localeStore, "覆盖国内直连、海外常用、广告拦截等基础规则"), _fs(21, 0, 23, 1))
                ),
                flxSpacer(6),
                p.bt(V1Copy.t(localeStore, "立即更新"), nil, _bf(26, 10, 22, false, false)) { await viewModel.triggerGeoSiteUpdate() }
            ).flxPad(12, 10),
            p.div(),
            flxH3(8,
                p.t(V1Copy.t(localeStore, "自动更新"), _fs(24, 1, 21)),
                flxSpacer(6),
                flxSegmented(labels: [V1Copy.t(localeStore, "每天"), V1Copy.t(localeStore, "每周"), V1Copy.t(localeStore, "手动")], selected: autoOpts.firstIndex(of: viewModel.v1State.geoAutoUpdate) ?? 0, palette: p, compact: true) { idx in
                    viewModel.v1State.geoAutoUpdate = autoOpts[idx]; viewModel.v1State.notifyChange()
                }
            ).flxPad(12, 9),
            p.div(),
            flxV2(6,
                flxH3(6,
                    p.t(V1Copy.t(localeStore, "规则库地址（支持自定义或镜像源）"), _fs(23, 1, 21)),
                    flxSpacer(4),
                    viewModel.v1State.geoSourceUrl != defaultUrl
                        ? _flxPlainBtn(p.t(V1Copy.t(localeStore, "恢复默认"), _fs(21, 0, 22))) {
                            viewModel.v1State.geoSourceUrl = defaultUrl; viewModel.v1State.notifyChange()
                            viewModel.showToast(V1Copy.t(localeStore, "已恢复默认规则库源"), tone: .info, logToRuntime: false)
                        }
                        : AnyView(EmptyView())
                ),
                flxTextField(defaultUrl, text: geoUrlBind, size: 11.5, color: p.textPrimary)
                    .flxPad(9, 6).flxBox(p, 9, 5, 6).ltrTechnicalField()
            ).flxPad(12, 10)
        ]).craftElevatedCard(palette: p, cornerRadius: 10)

        var rsSection: [AnyView] = [
            flxSp2(8,
                p.t(V1Copy.f(localeStore, "远程规则集（{0}）", "\(rSets.count)"), _fs(23, 1, 22)),
                p.b(V1Copy.t(localeStore, addOpen ? "收起" : "+ 新增规则集"), nil, _bf(24, 9, 22, false, false)) {
                    bag.wrappedValue.i ^= 1
                }
            )
        ]
        if addOpen {
            rsSection.append(
                flxV2(7,
                    flxTextField(V1Copy.t(localeStore, "规则集名称，如：游戏加速 / 公司内网"), text: draftName, size: 12, color: p.textPrimary)
                        .flxPad(9, 6).flxBox(p, 9, 5, 6),
                    flxH2(6,
                        flxTextField("https://rules.flx.dev/custom.mrs", text: draftUrl, size: 11.5, color: p.textPrimary)
                            .flxPad(9, 6).flxBox(p, 9, 5, 6).ltrTechnicalField(),
                        p.pbt(V1Copy.t(localeStore, "添加"), nil, _bf(28, 12, 22, false, _flxTrim(bag.wrappedValue.s1).isEmpty)) {
                            let ok = await viewModel.upsertRemoteRuleSet(name: bag.wrappedValue.s0, url: bag.wrappedValue.s1)
                            if ok { bag.wrappedValue.s0 = ""; bag.wrappedValue.s1 = ""; bag.wrappedValue.i &= ~1 }
                        }
                    )
                ).flxPad(10).flxBox(p, 4, 5, 8)
            )
        }
        let rsListCard: AnyView
        if rSets.isEmpty {
            rsListCard = p.t(V1Copy.t(localeStore, "暂无远程规则集，点右上角可订阅外部规则"), _fs(23, 0, 23))
                .flxFlexFrame(maxWidth: .infinity).flxPad(14, 16)
                .craftElevatedCard(palette: p, cornerRadius: 10)
        } else {
            var listRows: [AnyView] = []
            for (idx, item) in rSets.enumerated() {
                if idx > 0 { listRows.append(p.div()) }
                listRows.append(
                    flxH4(8,
                        flxV2(2,
                            flxH2(6, p.t(item.name, _fs(24, 1, 21, 1)), p.m(V1Copy.f(localeStore, "{0} 条", "\(item.ruleCount)"), _fs(20, 0, 22)).flxPadH(5).flxFrame(height: 17).flxBg(p, 10, 4)),
                            p.m("\(item.url) · \(item.updatedLabel == "刚刚" ? V1Copy.t(localeStore, "刚刚") : item.updatedLabel)", _fs(20, 0, 23, 5))
                        ).flxFillWLead(),
                        flxSpacer(4),
                        _flxPlainTask(p.ic("arrow.clockwise", _fs(21, 1, 22)).flxFrame(width: 24, height: 24)) {
                            await viewModel.refreshRemoteRuleSet(id: item.id)
                        }.flxHelp(V1Copy.t(localeStore, "刷新")),
                        _flxPlainTask(p.ic("xmark", _fs(20, 1, 23)).flxFrame(width: 24, height: 24)) {
                            await viewModel.removeRemoteRuleSet(id: item.id)
                        }.flxHelp(V1Copy.t(localeStore, "删除"))
                    ).flxPad(12, 9)
                )
            }
            rsListCard = flxVL(0, listRows).craftElevatedCard(palette: p, cornerRadius: 10)
        }
        rsSection.append(rsListCard)

        return flxVL(14, [
            flxSp2(8, p.t(V1Copy.t(localeStore, "分流规则库管理"), _fs(30, 2, 21)), _flxPlainBtn(p.ic("xmark", _fs(22, 2, 22)).flxFrame(width: 26, height: 26)) {
                viewModel.v1State.isRuleDbSheetPresented = false; viewModel.v1State.notifyChange()
            }),
            flxV2(6, p.t(V1Copy.t(localeStore, "内置开源规则库（GeoSite / GeoIP）"), _fs(23, 1, 22)), geoCard),
            flxVL(8, rsSection),
            flxH2(8, flxSpacer(), p.pb(V1Copy.t(localeStore, "完成"), nil, _bf(30, 16, 24, false, false)) {
                viewModel.v1State.isRuleDbSheetPresented = false; viewModel.v1State.notifyChange()
            })
        ])
        .flxPad(20).flxFrame(width: 496).flxFillBg(p.stage)
        .preferredColorScheme(themeController.preference.preferredColorScheme)
        .flxOnAppearTask { await viewModel.refreshRemoteRuleSets() }
    }
}
