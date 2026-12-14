// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Minimal unified modal for adding a subscription URL (`sub.fetch`)
/// or pasting share URIs / Clash / Shadowrocket / Surge configs (`nodes.import`).
struct AddNodeSheetView: View {
    @Environment(\.flxIsStaticSnapshot) private var isStaticSnapshot
    @ObservedObject var viewModel: AppViewModel
    @ObservedObject var localeStore: GlobalLocaleStore
    let palette: FlxThemePalette
    let onDismiss: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 10) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(localeStore.ui("add.title"))
                        .font(.system(size: 15.5, weight: .semibold))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                    Text(localeStore.ui("add.subtitle"))
                        .font(.system(size: 12))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer()
                Button {
                    onDismiss()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(palette.textSecondary.swiftUIColor)
                        .frame(width: 26, height: 26)
                        .background(Circle().fill(palette.bgSubtle.swiftUIColor))
                }
                .buttonStyle(.plain)
            }

            Group {
                if isStaticSnapshot {
                    Text(viewModel.addInputText)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .frame(maxWidth: .infinity, minHeight: 110, alignment: .topLeading)
                        .padding(10)
                } else {
                    TextEditor(text: $viewModel.addInputText)
                        .font(.system(size: 12, design: .monospaced))
                        .foregroundStyle(palette.textPrimary.swiftUIColor)
                        .scrollContentBackground(.hidden)
                        .padding(8)
                        .frame(minHeight: 116, maxHeight: 156)
                }
            }
            .background(
                RoundedRectangle(cornerRadius: 9)
                    .fill(palette.bgSubtle.swiftUIColor)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 9)
                    .strokeBorder(palette.borderHairline.swiftUIColor, lineWidth: 1)
            )
            .ltrTechnicalField()

            if let subResult = viewModel.lastSubFetchResult {
                successBanner(count: subResult.importedCount)
            } else if let importResult = viewModel.lastImportResult {
                successBanner(count: importResult.imported)
                if !importResult.legacyWarnings.isEmpty {
                    Text(localeStore.ui("add.legacy_hint"))
                        .font(.system(size: 11.5))
                        .foregroundStyle(palette.statusAmber.swiftUIColor)
                        .padding(9)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 7)
                                .fill(palette.statusAmberSubtle.swiftUIColor)
                        )
                }
            }

            if let err = viewModel.lastAddError, !err.isEmpty {
                Text(err)
                    .font(.system(size: 12))
                    .foregroundStyle(palette.statusDanger.swiftUIColor)
                    .padding(9)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: 7)
                            .fill(palette.statusDangerSubtle.swiftUIColor)
                    )
            }

            HStack(spacing: 10) {
                Button {
                    if let clip = NSPasteboard.general.string(forType: .string) {
                        viewModel.addInputText = clip
                    }
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "doc.on.clipboard")
                            .font(.system(size: 12))
                        Text(localeStore.ui("add.paste_clipboard"))
                            .font(.system(size: 12.5, weight: .medium))
                    }
                    .foregroundStyle(palette.accent.swiftUIColor)
                    .padding(.horizontal, 11)
                    .frame(height: 32)
                    .background(
                        RoundedRectangle(cornerRadius: 8)
                            .fill(palette.accentSubtle.swiftUIColor)
                    )
                }
                .buttonStyle(.plain)

                Spacer()

                Button(localeStore.ui("add.cancel")) {
                    onDismiss()
                }
                .buttonStyle(.plain)
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textSecondary.swiftUIColor)
                .padding(.horizontal, 14)
                .frame(height: 32)
                .background(
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.bgSubtle.swiftUIColor)
                )

                Button {
                    Task {
                        await viewModel.submitAddInput()
                        if viewModel.lastAddError == nil {
                            viewModel.addInputText = ""
                        }
                    }
                } label: {
                    Text(localeStore.ui(viewModel.isAddingNodes ? "add.adding" : "add.submit"))
                        .font(.system(size: 12.5, weight: .semibold))
                        .foregroundStyle(palette.accentContrast.swiftUIColor)
                        .padding(.horizontal, 16)
                        .frame(height: 32)
                        .background(
                            RoundedRectangle(cornerRadius: 8)
                                .fill(palette.accent.swiftUIColor)
                        )
                }
                .buttonStyle(.plain)
                .disabled(
                    viewModel.isAddingNodes
                        || viewModel.addInputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                )
            }
        }
        .padding(20)
        .frame(width: 460)
        .background(
            RoundedRectangle(cornerRadius: 14)
                .fill(palette.bgElevated.swiftUIColor)
                .shadow(color: Color.black.opacity(0.18), radius: 10, x: 0, y: 5)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(palette.borderStrong.swiftUIColor, lineWidth: 1)
        )
    }

    private func successBanner(count: Int) -> some View {
        HStack(spacing: 7) {
            Image(systemName: "checkmark.circle.fill")
                .font(.system(size: 13))
                .foregroundStyle(palette.statusSuccess.swiftUIColor)
            Text(localeStore.ui("add.success", params: ["count": "\(count)"]))
                .font(.system(size: 12.5, weight: .medium))
                .foregroundStyle(palette.textPrimary.swiftUIColor)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 7)
                .fill(palette.statusSuccessSubtle.swiftUIColor)
        )
    }
}
