// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Step-1 panels for Wave 16B zero-regex matcher kinds:
/// 4) Specific API / Endpoint (`api.openai.com:443/v1` -> auto split host / optional port / optional path)
/// 5) App + Target combo (select app or type process name + target domain/host)
struct AddRuleApiEndpointPanel: View {
    @Binding var endpointInput: String
    let parsed: ParsedApiEndpoint?
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 10) {
            TextField(localeStore.ui("rules.api_placeholder"), text: $endpointInput)
                .flxPlainTextField()
                .flxSetFont(flxFont(12.5, .regular, .monospaced))
                .flxFg(palette.textPrimary)
                .ltrTechnicalField()
                .flxPad(.horizontal, 12)
                .flxFrame(height: 36)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)

            if let parsed {
                FlxHStack(spacing: 6) {
                    endpointTokenBadge(
                        label: localeStore.ui("rules.api_host_label"),
                        value: parsed.host
                    )
                    if let port = parsed.port {
                        endpointTokenBadge(
                            label: localeStore.ui("rules.api_port_label"),
                            value: "\(port)"
                        )
                    }
                    if let path = parsed.pathPrefix {
                        endpointTokenBadge(
                            label: localeStore.ui("rules.api_path_label"),
                            value: path
                        )
                    }
                }
            } else {
                flxText(localeStore.ui("rules.api_hint"), 11.5, .regular, palette.textSecondary)
                    .flxFixed(horizontal: false, vertical: true)
            }
        }
        .flxPad(.vertical, 4)
    }

    private func endpointTokenBadge(label: String, value: String) -> AnyView {
        FlxHStack(spacing: 4) {
            flxText(label, 10.5, .medium, palette.textTertiary)
            flxText(value, 11, .medium, palette.statusGreen, .monospaced)
                .flxLineLimit(1, trunc: .tail)
                .ltrTechnicalField()
        }
        .flxPad(.horizontal, 8)
        .flxFrame(height: 24)
        .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6)
    }
}

struct AddRuleProcessTargetPanel: View {
    let installedApps: [InstalledAppInfo]
    @Binding var processInput: String
    @Binding var targetInput: String
    let previewHost: String
    let palette: FlxCraftPalette
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: AnyView {
        FlxVStack(alignment: .leading, spacing: 10) {
            FlxVStack(alignment: .leading, spacing: 5) {
                FlxHStack {
                    flxText(localeStore.ui("rules.combo_app_label"), 11, .medium, palette.textSecondary)
                    Spacer()
                    if !installedApps.isEmpty {
                        Menu {
                            ForEach(installedApps.prefix(24)) { app in
                                Button {
                                    processInput = app.matchIdentifier
                                } label: {
                                    if processInput == app.matchIdentifier {
                                        Label(app.name, systemImage: "checkmark")
                                    } else {
                                        Text(app.name)
                                    }
                                }
                            }
                        } label: {
                            FlxHStack(spacing: 4) {
                                Image(systemName: "app")
                                    .flxSetFont(flxFont(10.5))
                                Text(localeStore.ui("rules.kind_app"))
                                    .flxSetFont(flxFont(11, .medium))
                            }
                            .flxFg(palette.accent)
                        }
                        .flxBorderlessMenu()
                        .fixedSize()
                    }
                }

                TextField(localeStore.ui("rules.combo_app_placeholder"), text: $processInput)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(12.5))
                    .flxFg(palette.textPrimary)
                    .flxPad(.horizontal, 12)
                    .flxFrame(height: 34)
                    .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
            }

            FlxVStack(alignment: .leading, spacing: 5) {
                flxText(localeStore.ui("rules.combo_target_label"), 11, .medium, palette.textSecondary)

                TextField(localeStore.ui("rules.combo_target_placeholder"), text: $targetInput)
                    .flxPlainTextField()
                    .flxSetFont(flxFont(12.5, .regular, .monospaced))
                    .flxFg(palette.textPrimary)
                    .ltrTechnicalField()
                    .flxPad(.horizontal, 12)
                    .flxFrame(height: 34)
                    .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
            }

            let cleanProc = processInput.trimmingCharacters(in: .whitespacesAndNewlines)
            if !cleanProc.isEmpty && !previewHost.isEmpty {
                FlxHStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusGreen, size: 5.5)
                    Text(
                        localeStore.ui(
                            "rules.combo_preview",
                            params: ["process": cleanProc, "target": previewHost]
                        )
                    )
                    .flxSetFont(flxFont(11.5, .medium))
                    .flxFg(palette.statusGreen)
                    .flxLineLimit(1, trunc: .tail)
                }
            }
        }
        .flxPad(.vertical, 2)
    }
}
