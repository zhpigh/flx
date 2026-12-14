// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

/// Renders 6 authentic 2x Retina native macOS SwiftUI screenshots via `ImageRenderer`
/// (scale = 2.0, real macOS CoreText / SF Symbols / SwiftUI layout pipeline).
@MainActor
enum EvidenceScreenshotExporter {
    static func renderAll(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)

        try renderMainWindow(
            filename: "01-macos-light-connect.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceFixtures.configureLightConnect
        )
        try renderMainWindow(
            filename: "02-macos-dark-connect.png",
            to: outputDir,
            theme: .dark,
            locale: "zh-Hans",
            configure: EvidenceFixtures.configureDarkConnect
        )
        try renderMainWindow(
            filename: "03-macos-empty-onboarding.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceFixtures.configureEmptyOnboarding
        )
        try renderMainWindow(
            filename: "04-macos-devices-pair.png",
            to: outputDir,
            theme: .light,
            locale: "zh-Hans",
            configure: EvidenceFixtures.configureDevicesAndPairModal
        )
        try renderMainWindow(
            filename: "05-macos-settings.png",
            to: outputDir,
            theme: .system,
            locale: "zh-Hans",
            systemAppearance: .light,
            configure: EvidenceFixtures.configureSettings
        )
        try renderMenuBarPopover(
            filename: "06-macos-menubar-popover.png",
            to: outputDir
        )
    }

    private static func renderMainWindow(
        filename: String,
        to outputDir: URL,
        theme: ThemePreference,
        locale: String,
        systemAppearance: EffectiveAppearance? = nil,
        configure: (AppViewModel) -> Void
    ) throws {
        let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(
            theme: theme,
            locale: locale,
            systemAppearance: systemAppearance
        )
        configure(vm)

        let palette = tc.palette
        let isRtl = ls.direction == .rtl
        let windowView = MainControlWindow(
            viewModel: vm,
            themeController: tc,
            localeStore: ls,
            autoStartPolling: false,
            attachWindowZeroFouc: false
        )
        .environment(\.flxIsStaticSnapshot, true)
        .frame(width: 840, height: 580)
        .overlay(alignment: isRtl ? .topTrailing : .topLeading) {
            HStack(spacing: 8) {
                Circle().fill(Color(red: 1.0, green: 0.37, blue: 0.34)).frame(width: 12, height: 12)
                Circle().fill(Color(red: 0.99, green: 0.74, blue: 0.18)).frame(width: 12, height: 12)
                Circle().fill(Color(red: 0.15, green: 0.79, blue: 0.25)).frame(width: 12, height: 12)
            }
            .padding(.top, 16)
            .padding(isRtl ? .trailing : .leading, 16)
            .environment(\.layoutDirection, .leftToRight)
        }
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderStrong.swiftUIColor, lineWidth: 1)
        )

        try savePNG(view: windowView, to: outputDir.appendingPathComponent(filename), scale: 2.0)
    }

    private static func renderMenuBarPopover(filename: String, to outputDir: URL) throws {
        let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(theme: .dark, locale: "zh-Hans")
        let palette = tc.palette
        let popoverView = MenuBarPopoverView(
            viewModel: vm,
            themeController: tc,
            localeStore: ls,
            openMainWindow: {}
        )
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(palette.borderStrong.swiftUIColor, lineWidth: 1)
        )
        .padding(16)
        .background(palette.bgCanvas.swiftUIColor)

        try savePNG(view: popoverView, to: outputDir.appendingPathComponent(filename), scale: 2.0)
    }

    private static func savePNG<V: View>(view: V, to url: URL, scale: CGFloat) throws {
        let renderer = ImageRenderer(content: view)
        renderer.scale = scale
        guard let cgImage = renderer.cgImage else {
            throw NSError(
                domain: "EvidenceScreenshotExporter",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "Failed to render \(url.lastPathComponent)"]
            )
        }
        try EvidencePngEncoder.writeIndexedPNG(cgImage: cgImage, to: url)
    }
}
