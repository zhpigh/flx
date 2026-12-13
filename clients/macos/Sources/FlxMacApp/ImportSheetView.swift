// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Universal one-click paste importer (`nodes.import`) supporting Clash YAML, Shadowrocket,
/// Surge, `wg-quick`, OpenVPN (`.ovpn`), and standard share URIs.
/// Renders restrained amber hairline warnings when legacy weak-crypto protocols are detected.
struct ImportSheetView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette
    let onDismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(localeStore.ui("import.title"))
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                    Text(localeStore.ui("import.subtitle"))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                }
                Spacer()
                Button {
                    onDismiss()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .frame(width: 26, height: 26)
                        .background(RoundedRectangle(cornerRadius: 6).fill(palette.bgSubtle.swiftUIColor))
                }
                .buttonStyle(.plain)
            }

            Group {
                if isStaticSnapshot {
                    Text(viewModel.importPayloadInput)
                        .font(.system(size: 11.5, design: .monospaced))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .lineSpacing(3)
                        .frame(maxWidth: .infinity, minHeight: 116, alignment: .topLeading)
                        .padding(12)
                } else {
                    TextEditor(text: $viewModel.importPayloadInput)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .scrollContentBackground(.hidden)
                        .padding(10)
                        .frame(minHeight: 132, maxHeight: 168)
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(palette.bgSubtle.swiftUIColor)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
            )
            .ltrTechnicalField()

            if let result = viewModel.lastImportResult {
                importSummaryView(result)
            }

            if let errorText = viewModel.lastImportError, !errorText.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle")
                        .font(.system(size: 12))
                        .foregroundStyle(palette.statusDanger.swiftUIColor)
                    Text(errorText)
                        .font(.system(size: 12))
                        .foregroundStyle(palette.statusDanger.swiftUIColor)
                        .lineLimit(3)
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 7)
                        .fill(palette.statusDangerSubtle.swiftUIColor)
                )
            }

            Rectangle()
                .fill(palette.borderHairline.swiftUIColor)
                .frame(height: 1)

            HStack(spacing: 10) {
                Spacer()
                Button(localeStore.ui("import.cancel")) {
                    onDismiss()
                }
                .buttonStyle(.plain)
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .padding(.horizontal, 14)
                .frame(height: 34)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.bgSubtle.swiftUIColor)
                )

                Button {
                    Task { await viewModel.importPastedConfig() }
                } label: {
                    Text(localeStore.ui(viewModel.isImporting ? "import.importing" : "import.action"))
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(palette.accentContrast.swiftUIColor)
                        .padding(.horizontal, 16)
                        .frame(height: 34)
                        .background(
                            RoundedRectangle(cornerRadius: 8)
                                .fill(palette.accent.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .disabled(
                    viewModel.isImporting
                        || viewModel.importPayloadInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                )
            }
        }
        .padding(20)
        .frame(width: 520)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(palette.bgElevated.swiftUIColor)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderStrong.swiftUIColor, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(0.28), radius: 22, x: 0, y: 12)
    }

    private func importSummaryView(_ result: NodesImportResult) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "checkmark.circle")
                    .font(.system(size: 12.5))
                    .foregroundStyle(palette.statusSuccess.swiftUIColor)
                Text(localeStore.ui(
                    "import.success",
                    params: ["count": "\(result.imported)", "format": result.format]
                ))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
                Spacer()
                Text("v\(result.stateVersion)")
                    .font(.system(size: 11, design: .monospaced))
                    .monospacedDigit()
                    .foregroundStyle(palette.textMuted.swiftUIColor)
                    .ltrTechnicalField()
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(
                RoundedRectangle(cornerRadius: 7)
                    .fill(palette.statusSuccessSubtle.swiftUIColor)
            )

            // Restrained amber hairline strip for legacy weak-crypto warnings
            if !result.legacyWarnings.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Image(systemName: "exclamationmark.shield")
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(palette.statusAmber.swiftUIColor)
                        Text(localeStore.ui("import.legacy_title"))
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(palette.statusAmber.swiftUIColor)
                    }

                    ForEach(result.legacyWarnings) { warning in
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 6) {
                                Text(warning.nodeName)
                                    .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                                    .foregroundStyle(palette.textPrimary.swiftUIColor)
                                    .ltrTechnicalField()
                                Text(warning.protocolName.uppercased())
                                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                                    .foregroundStyle(palette.statusAmber.swiftUIColor)
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1.5)
                                    .background(
                                        RoundedRectangle(cornerRadius: 4)
                                            .fill(palette.bgRaised.swiftUIColor)
                                    )
                                    .ltrTechnicalField()
                            }
                            Text(warning.detail)
                                .font(.system(size: 11.5))
                                .foregroundStyle(palette.textSecondary.swiftUIColor)
                                .fixedSize(horizontal: false, vertical: true)
                            if !warning.recommendedUpgrades.isEmpty {
                                Text(localeStore.ui(
                                    "import.legacy_upgrade",
                                    params: ["targets": warning.recommendedUpgrades.joined(separator: ", ")]
                                ))
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(palette.statusAmber.swiftUIColor)
                            }
                        }
                        .padding(.leading, 8)
                        .overlay(alignment: .leading) {
                            Rectangle()
                                .fill(palette.statusAmber.swiftUIColor)
                                .frame(width: 2)
                        }
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 7)
                        .fill(palette.statusAmberSubtle.swiftUIColor)
                )
            }
        }
    }
}
