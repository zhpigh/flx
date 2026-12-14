// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Native macOS `.sheet` for adding a subscription URL (`sub.fetch`)
/// or pasting share URIs / Clash / Shadowrocket / Surge configs (`nodes.import`).
struct AddNodeSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var themeController: ThemeController
    @ObservedObject var localeStore: GlobalLocaleStore

    private var palette: FlxCraftPalette {
        FlxCraftPalette.resolve(themeController.resolvedTheme)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localeStore.ui("add.title"))
                    .font(.system(size: 15, weight: .semibold))
                    .tracking(-0.2)
                    .foregroundStyle(palette.textPrimary)
                Text(localeStore.ui("add.subtitle"))
                    .font(.system(size: 12))
                    .foregroundStyle(palette.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            TextEditor(text: $viewModel.addInputText)
                .font(.system(size: 12, design: .monospaced))
                .scrollContentBackground(.hidden)
                .padding(8)
                .frame(minHeight: 120, maxHeight: 160)
                .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(palette.cardBorder, lineWidth: 0.5)
                }
                .ltrTechnicalField()

            if let subResult = viewModel.lastSubFetchResult {
                Label(
                    localeStore.ui("add.success", params: ["count": "\(subResult.importedCount)"]),
                    systemImage: "checkmark.circle.fill"
                )
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.statusGreen)
            } else if let importResult = viewModel.lastImportResult {
                Label(
                    localeStore.ui("add.success", params: ["count": "\(importResult.imported)"]),
                    systemImage: "checkmark.circle.fill"
                )
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.statusGreen)

                if !importResult.legacyWarnings.isEmpty {
                    Label(localeStore.ui("add.legacy_hint"), systemImage: "exclamationmark.triangle.fill")
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusAmber)
                }
            }

            if let err = viewModel.lastAddError, !err.isEmpty {
                Label(err, systemImage: "xmark.circle.fill")
                    .font(.system(size: 12))
                    .foregroundStyle(palette.statusRed)
            }

            HStack(spacing: 8) {
                CraftBorderedButton(
                    title: localeStore.ui("add.paste_clipboard"),
                    systemImage: "doc.on.clipboard",
                    height: 32,
                    horizontalPadding: 12,
                    palette: palette
                ) {
                    if let clip = NSPasteboard.general.string(forType: .string) {
                        viewModel.addInputText = clip
                    }
                }

                Spacer()

                CraftBorderedButton(
                    title: localeStore.ui("add.cancel"),
                    height: 32,
                    horizontalPadding: 14,
                    palette: palette
                ) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)

                let submitDisabled = viewModel.isAddingNodes
                    || viewModel.addInputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                CraftPrimaryButton(
                    title: localeStore.ui(viewModel.isAddingNodes ? "add.adding" : "add.submit"),
                    height: 32,
                    horizontalPadding: 16,
                    fontSize: 12.5,
                    palette: palette,
                    disabled: submitDisabled
                ) {
                    Task {
                        await viewModel.submitAddInput()
                        if viewModel.lastAddError == nil {
                            viewModel.addInputText = ""
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 456)
        .background(palette.stage)
    }
}
