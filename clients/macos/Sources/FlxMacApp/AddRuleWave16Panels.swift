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
        AnyView(VStack(alignment: .leading, spacing: 10) {
            TextField(localeStore.ui("rules.api_placeholder"), text: $endpointInput)
                .textFieldStyle(.plain)
                .font(.system(size: 12.5, design: .monospaced))
                .foregroundStyle(palette.textPrimary)
                .ltrTechnicalField()
                .padding(.horizontal, 12)
                .frame(height: 36)
                .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)

            if let parsed {
                HStack(spacing: 6) {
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
                Text(localeStore.ui("rules.api_hint"))
                    .font(.system(size: 11.5))
                    .foregroundStyle(palette.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.vertical, 4))
    }

    private func endpointTokenBadge(label: String, value: String) -> AnyView {
        AnyView(HStack(spacing: 4) {
            Text(label)
                .font(.system(size: 10.5, weight: .medium))
                .foregroundStyle(palette.textTertiary)
            Text(value)
                .font(.system(size: 11, weight: .medium, design: .monospaced))
                .foregroundStyle(palette.statusGreen)
                .lineLimit(1)
                .truncationMode(.tail)
                .ltrTechnicalField()
        }
        .padding(.horizontal, 8)
        .frame(height: 24)
        .craftBoxSurface(fill: palette.badgeFill, border: palette.badgeBorder, radius: 6))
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
        AnyView(VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 5) {
                HStack {
                    Text(localeStore.ui("rules.combo_app_label"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(palette.textSecondary)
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
                            HStack(spacing: 4) {
                                Image(systemName: "app")
                                    .font(.system(size: 10.5))
                                Text(localeStore.ui("rules.kind_app"))
                                    .font(.system(size: 11, weight: .medium))
                            }
                            .foregroundStyle(palette.accent)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                    }
                }

                TextField(localeStore.ui("rules.combo_app_placeholder"), text: $processInput)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12.5))
                    .foregroundStyle(palette.textPrimary)
                    .padding(.horizontal, 12)
                    .frame(height: 34)
                    .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
            }

            VStack(alignment: .leading, spacing: 5) {
                Text(localeStore.ui("rules.combo_target_label"))
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(palette.textSecondary)

                TextField(localeStore.ui("rules.combo_target_placeholder"), text: $targetInput)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12.5, design: .monospaced))
                    .foregroundStyle(palette.textPrimary)
                    .ltrTechnicalField()
                    .padding(.horizontal, 12)
                    .frame(height: 34)
                    .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 8)
            }

            let cleanProc = processInput.trimmingCharacters(in: .whitespacesAndNewlines)
            if !cleanProc.isEmpty && !previewHost.isEmpty {
                HStack(spacing: 6) {
                    CraftStatusDot(color: palette.statusGreen, size: 5.5)
                    Text(
                        localeStore.ui(
                            "rules.combo_preview",
                            params: ["process": cleanProc, "target": previewHost]
                        )
                    )
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(palette.statusGreen)
                    .lineLimit(1)
                    .truncationMode(.tail)
                }
            }
        }
        .padding(.vertical, 2))
    }
}
