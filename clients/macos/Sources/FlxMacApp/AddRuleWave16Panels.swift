// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Step-1 panels for Wave 16B zero-regex matcher kinds.
@MainActor @inline(never)
func AddRuleApiEndpointPanel(endpointInput: Binding<String>, parsed: ParsedApiEndpoint?, palette: FlxCraftPalette, localeStore: GlobalLocaleStore) -> AnyView {
    func tokenBadge(_ label: String, _ value: String) -> AnyView {
        flxHList(spacing: 4, [
            flxText(label, 10.5, .medium, palette.textTertiary),
            flxText(value, 11, .medium, palette.statusGreen, .monospaced).flxLineLimit(1, trunc: .tail).ltrTechnicalField()
        ]).flxPadH(8).flxFrame(height: 24).craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6)
    }
    let detail: AnyView
    if let parsed {
        var badges: [AnyView] = [tokenBadge(localeStore.ui("rules.api_host_label"), parsed.host)]
        if let port = parsed.port { badges.append(tokenBadge(localeStore.ui("rules.api_port_label"), "\(port)")) }
        if let path = parsed.pathPrefix { badges.append(tokenBadge(localeStore.ui("rules.api_path_label"), path)) }
        detail = flxHList(spacing: 6, badges)
    } else {
        detail = flxUi(localeStore, "rules.api_hint", 11.5, .regular, palette.textSecondary).flxWrap()
    }
    return flxVL(10, [
        flxTextField(localeStore.ui("rules.api_placeholder"), text: endpointInput, size: 12.5, design: .monospaced, color: palette.textPrimary)
            .ltrTechnicalField().flxPadH(12).flxFrame(height: 36)
            .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8),
        detail
    ]).flxPad(.vertical, 4)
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
    var appHdr: [AnyView] = [flxUi(localeStore, "rules.combo_app_label", 11, .medium, palette.textSecondary), flxSpacer()]
    if !installedApps.isEmpty {
        let aItems: [FlxMenuItem] = installedApps.prefix(24).map { app in
            .item(app.name, icon: procVal == app.matchIdentifier ? "checkmark" : nil) { processInput.wrappedValue = app.matchIdentifier }
        }
        appHdr.append(flxMenu(aItems, label: flxHList(spacing: 4, [flxIcon("app", 10.5, .regular, palette.accent), flxUi(localeStore, "rules.kind_app", 11, .medium, palette.accent)]), hiddenIndicator: false, fixed: true))
    }
    var rows: [AnyView] = [
        flxVL(5, [
            flxHList(spacing: 6, appHdr),
            flxTextField(localeStore.ui("rules.combo_app_placeholder"), text: processInput, size: 12.5, color: palette.textPrimary)
                .flxPadH(12).flxFrame(height: 34).craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
        ]),
        flxVL(5, [
            flxUi(localeStore, "rules.combo_target_label", 11, .medium, palette.textSecondary),
            flxTextField(localeStore.ui("rules.combo_target_placeholder"), text: targetInput, size: 12.5, design: .monospaced, color: palette.textPrimary)
                .ltrTechnicalField().flxPadH(12).flxFrame(height: 34).craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
        ])
    ]
    let cleanProc = procVal.trimmingCharacters(in: .whitespacesAndNewlines)
    if !cleanProc.isEmpty && !previewHost.isEmpty {
        rows.append(flxHList(spacing: 6, [
            CraftStatusDot(color: palette.statusGreen, size: 5.5),
            flxText(localeStore.ui("rules.combo_preview", params: ["process": cleanProc, "target": previewHost]), 11.5, .medium, palette.statusGreen).flxLineLimit(1, trunc: .tail)
        ]))
    }
    return flxVL(10, rows).flxPad(.vertical, 2)
}
