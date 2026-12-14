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
            filename: "01-macos-light-main.png",
            to: outputDir,
            theme: .light,
            locale: "en",
            configure: EvidenceFixtures.configureLightMain
        )
        try renderMainWindow(
            filename: "02-macos-dark-mesh-heal.png",
            to: outputDir,
            theme: .dark,
            locale: "en",
            configure: EvidenceFixtures.configureDarkMeshHeal
        )
        try renderMainWindow(
            filename: "03-macos-midnight-import-warning.png",
            to: outputDir,
            theme: .midnight,
            locale: "en",
            configure: EvidenceFixtures.configureMidnightImportWarning
        )
        try renderMainWindow(
            filename: "04-macos-warm-paper-ai-lease.png",
            to: outputDir,
            theme: .warmPaper,
            locale: "en",
            configure: EvidenceFixtures.configureWarmPaperAiLease
        )
        try renderMainWindow(
            filename: "05-macos-high-contrast-ar-rtl.png",
            to: outputDir,
            theme: .highContrast,
            locale: "ar",
            configure: EvidenceFixtures.configureHighContrastArabicRtl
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
        configure: (AppViewModel) -> Void
    ) throws {
        let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(theme: theme, locale: locale)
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
        .frame(width: 1080, height: 680)
        .overlay(alignment: isRtl ? .topTrailing : .topLeading) {
            // Subtle macOS traffic-light alignment markers (8 + 52 + 8 = 68pt rail)
            HStack(spacing: 8) {
                Circle().fill(Color(red: 1.0, green: 0.37, blue: 0.34)).frame(width: 12, height: 12)
                Circle().fill(Color(red: 0.99, green: 0.74, blue: 0.18)).frame(width: 12, height: 12)
                Circle().fill(Color(red: 0.15, green: 0.79, blue: 0.25)).frame(width: 12, height: 12)
            }
            .padding(.top, 18)
            .padding(isRtl ? .trailing : .leading, 8)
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
        let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(theme: .dark, locale: "en")
        let nowMs: UInt64 = 1_760_000_000_000
        vm.isolatedProxies = [
            IsolatedProxyInfo(
                proxyId: "px-02",
                listenAddr: "127.0.0.1:59104",
                outbound: "jp-tokyo-01",
                actorId: "codex",
                reason: "isolated fetch",
                expiresAtMs: nowMs + 95_000
            )
        ]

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
