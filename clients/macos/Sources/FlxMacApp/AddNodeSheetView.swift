// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Native macOS `.sheet` for adding a subscription URL (`sub.fetch`)
/// or pasting share URIs / Clash / Shadowrocket / Surge configs (`nodes.import`).
struct AddNodeSheetView: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text(localeStore.ui("add.title"))
                    .font(.headline)
                Text(localeStore.ui("add.subtitle"))
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            TextEditor(text: $viewModel.addInputText)
                .font(.callout.monospaced())
                .frame(minHeight: 124, maxHeight: 160)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .ltrTechnicalField()

            if let subResult = viewModel.lastSubFetchResult {
                Label(
                    localeStore.ui("add.success", params: ["count": "\(subResult.importedCount)"]),
                    systemImage: "checkmark.circle.fill"
                )
                .font(.callout)
                .foregroundStyle(.green)
            } else if let importResult = viewModel.lastImportResult {
                Label(
                    localeStore.ui("add.success", params: ["count": "\(importResult.imported)"]),
                    systemImage: "checkmark.circle.fill"
                )
                .font(.callout)
                .foregroundStyle(.green)

                if !importResult.legacyWarnings.isEmpty {
                    Label(localeStore.ui("add.legacy_hint"), systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.orange)
                }
            }

            if let err = viewModel.lastAddError, !err.isEmpty {
                Label(err, systemImage: "xmark.circle.fill")
                    .font(.callout)
                    .foregroundStyle(.red)
            }

            HStack(spacing: 10) {
                Button {
                    if let clip = NSPasteboard.general.string(forType: .string) {
                        viewModel.addInputText = clip
                    }
                } label: {
                    Label(localeStore.ui("add.paste_clipboard"), systemImage: "doc.on.clipboard")
                }
                .buttonStyle(.bordered)

                Spacer()

                Button(localeStore.ui("add.cancel"), role: .cancel) {
                    dismiss()
                }
                .keyboardShortcut(.cancelAction)

                Button(localeStore.ui(viewModel.isAddingNodes ? "add.adding" : "add.submit")) {
                    Task {
                        await viewModel.submitAddInput()
                        if viewModel.lastAddError == nil {
                            viewModel.addInputText = ""
                        }
                    }
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(
                    viewModel.isAddingNodes
                        || viewModel.addInputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                )
            }
        }
        .padding(20)
        .frame(width: 460)
    }
}
