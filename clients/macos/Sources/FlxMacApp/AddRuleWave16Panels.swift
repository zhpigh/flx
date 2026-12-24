// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Step-1 panels for Wave 16B zero-regex matcher kinds.
@MainActor @inline(never)
func AddRuleApiEndpointPanel(endpointInput: Binding<String>, parsed: ParsedApiEndpoint?, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    func tokenBadge(_ label: String, _ value: String) -> AnyView {
        flxH2(4, palette.t(label, _fs(21, 1, 23)), palette.m(value, _fs(22, 1, 28)).flxLineLimit(1, trunc: .tail).ltrTechnicalField()).flxPill(palette, 24, 8, 17, 18, 6)
    }
    let detail: AnyView
    if let parsed {
        var badges: [AnyView] = [tokenBadge(localeStore.ui(_Uk.rules_api_host_label), parsed.host)]
        if let port = parsed.port { badges.append(tokenBadge(localeStore.ui(_Uk.rules_api_port_label), "\(port)")) }
        if let path = parsed.pathPrefix { badges.append(tokenBadge(localeStore.ui(_Uk.rules_api_path_label), path)) }
        detail = flxHL(6, badges)
    } else {
        detail = palette.u(localeStore, _Uk.rules_api_hint, _fs(23, 0, 22, 2))
    }
    return flxV2(10, flxTextField(localeStore.ui(_Uk.rules_api_placeholder), text: endpointInput, size: 12.5, design: .monospaced, color: palette.textPrimary)
            .ltrTechnicalField().flxPadH(12).flxFrame(height: 36)
            .flxBox(palette, 3, 5, 8), detail).flxPad(.vertical, 4)
}

@MainActor @inline(never)
func AddRuleProcessTargetPanel(
    installedApps: [InstalledAppInfo],
    processInput: Binding<String>,
    targetInput: Binding<String>,
    previewHost: String,
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore
) -> AnyView {
    let procVal = processInput.wrappedValue
    var appHdr: [AnyView] = [palette.u(localeStore, _Uk.rules_combo_app_label, _fs(22, 1, 22)), flxSpacer()]
    if !installedApps.isEmpty {
        let aItems: [FlxMenuItem] = installedApps.prefix(24).map { app in
            .item(app.name, icon: procVal == app.matchIdentifier ? "checkmark" : nil) { processInput.wrappedValue = app.matchIdentifier }
        }
        appHdr.append(flxMenu(aItems, label: flxH2(4, palette.ic("app", _fs(21, 0, 25)), palette.u(localeStore, _Uk.rules_kind_app, _fs(22, 1, 25))), hiddenIndicator: false, fixed: true))
    }
    var rows: [AnyView] = [
        flxV2(5, flxHL(6, appHdr), flxTextField(localeStore.ui(_Uk.rules_combo_app_placeholder), text: processInput, size: 12.5, color: palette.textPrimary)
                .flxPill(palette, 34, 12, 3, 5, 8)),
        flxV2(5, palette.u(localeStore, _Uk.rules_combo_target_label, _fs(22, 1, 22)), flxTextField(localeStore.ui(_Uk.rules_combo_target_placeholder), text: targetInput, size: 12.5, design: .monospaced, color: palette.textPrimary)
                .ltrTechnicalField().flxPill(palette, 34, 12, 3, 5, 8))
    ]
    let cleanProc = _flxTrim(procVal)
    if !cleanProc.isEmpty && !previewHost.isEmpty {
        rows.append(flxH2(6, palette.dot(28, 5.5), palette.t(localeStore.ui(_Uk.rules_combo_preview, "process", cleanProc, "target", previewHost), _fs(23, 1, 28)).flxLineLimit(1, trunc: .tail)))
    }
    return flxVL(10, rows).flxPad(.vertical, 2)
}
