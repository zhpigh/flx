// SPDX-License-Identifier: Apache-2.0

#if FLX_INCLUDE_EVIDENCE
import AppKit
import FlxClientCore
import SwiftUI

/// Renders 6 authentic 2x Retina native macOS screenshots using real AppKit `NSWindow` +
/// `NSHostingController` + `NSAppearance` (`.aqua` / `.darkAqua`) — zero fake traffic lights
/// and zero `ImageRenderer` mock substitutes.
@MainActor
enum EvidenceScreenshotExporter {
    static func renderAll(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)

        try renderMainWindow(filename: "00-macos-light-home.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
        try renderMainWindow(filename: "01-macos-light-connect.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureLightConnect)
        try renderMainWindow(filename: "02-macos-dark-connect.png", to: outputDir, theme: .dark, locale: "zh-Hans", initialDetailStripExpanded: true, initialInspectorPresented: true, configure: EvidenceFixtures.configureDarkConnect)
        try renderMainWindow(filename: "03-macos-ai-governance.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureAiGovernance)
        try renderMainWindow(filename: "04-macos-devices-pair.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureDevicesAndPairModal)
        try renderMainWindow(filename: "05-macos-settings.png", to: outputDir, theme: .system, locale: "zh-Hans", systemAppearance: .light, configure: EvidenceFixtures.configureSettings)
        try renderMenuBarPopover(filename: "06-macos-menubar-popover.png", to: outputDir)
        try renderMainWindow(filename: "07-macos-rules.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureRulesPage)
        try renderMainWindow(filename: "08-macos-logs.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureLogsPage)
    }

    static func renderWave16B(to outputDir: URL) throws {
        try FileManager.default.createDirectory(at: outputDir, withIntermediateDirectories: true)
        try renderMainWindow(filename: "w16b-01-light-rules.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureRulesPage)
        try renderMainWindow(filename: "w16b-02-dark-rules.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureRulesPage)
        try renderMainWindow(filename: "w16b-03-light-add-rule-sheet.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureAddRuleModal)
        try renderMainWindow(filename: "w16b-04-dark-add-rule-sheet.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureAddRuleModal)
        try renderMainWindow(filename: "w16b-05-light-connect-auto.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureLightConnect)
        try renderMainWindow(filename: "w16b-06-dark-connect-node-policy.png", to: outputDir, theme: .dark, locale: "zh-Hans", initialDetailStripExpanded: true, initialInspectorPresented: true, configure: EvidenceFixtures.configureDarkConnect)
        try renderMainWindow(filename: "w16b-07-light-connect-node-policy.png", to: outputDir, theme: .light, locale: "zh-Hans", initialDetailStripExpanded: true, initialInspectorPresented: true, configure: EvidenceFixtures.configureDarkConnect)
        try renderMainWindow(filename: "w16b-08-light-settings.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureSettings)
        try renderMainWindow(filename: "w16b-09-dark-settings.png", to: outputDir, theme: .dark, locale: "zh-Hans", configure: EvidenceFixtures.configureSettings)
        try renderMainWindow(filename: "w16b-10-light-home-auto.png", to: outputDir, theme: .light, locale: "zh-Hans", configure: EvidenceFixtures.configureHome)
    }

    static func renderMainWindow(
        filename: String,
        to outputDir: URL,
        theme: ThemePreference,
        locale: String,
        systemAppearance: EffectiveAppearance? = nil,
        initialDetailStripExpanded: Bool = false,
        initialInspectorPresented: Bool = false,
        configure: (AppViewModel) -> Void
    ) throws {
        try autoreleasepool {
            let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(
                theme: theme,
                locale: locale,
                systemAppearance: systemAppearance
            )
            configure(vm)

            let targetAppearance = tc.resolvedTheme.nsAppearance
            let palette = FlxCraftPalette.resolve(tc.resolvedTheme)
            NSApp.appearance = targetAppearance

            let rootView = MainControlWindow(
                viewModel: vm,
                themeController: tc,
                localeStore: ls,
                autoStartPolling: false,
                attachWindowZeroFouc: false,
                initialDetailStripExpanded: initialDetailStripExpanded,
                initialInspectorPresented: initialInspectorPresented
            )
            .environment(\.controlActiveState, .key)
            .frame(width: 920, height: 620)

            let controller = NSHostingController(rootView: rootView)
            let window = ActiveOffscreenWindow(contentViewController: controller)
            window.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            window.titlebarAppearsTransparent = true
            window.titleVisibility = .hidden
            window.title = ls.ui(pageTitleKey(for: vm.activePage))
            window.appearance = targetAppearance
            window.backgroundColor = palette.stageNSColor
            window.isReleasedWhenClosed = false
            window.setContentSize(NSSize(width: 920, height: 620))
            window.setFrameOrigin(NSPoint(x: -16_000, y: -16_000))
            window.orderBack(nil)

            let hasModal = vm.isPairSheetPresented || vm.isAddSheetPresented || vm.isSubManagerSheetPresented
                || vm.isAddRuleSheetPresented || vm.wave3031.isGroupSheetPresented || vm.wave3031.isFeedbackSheetPresented
                || vm.wave3031.isNewCircleSheetPresented || vm.v1State.isRuleDbSheetPresented
                || vm.v1State.isDeviceEditSheetPresented || vm.v1State.isNodeModalPresented || vm.v1State.isSubModalPresented
            pumpRunLoop(seconds: hasModal ? 0.45 : 0.30)
            clearTextFieldChromeAndFocus(in: window)
            window.layoutIfNeeded()
            window.displayIfNeeded()

            guard let captureTarget = window.contentView?.superview ?? window.contentView else {
                window.close()
                throw makeError(1, "Missing NSWindow view hierarchy for \(filename)")
            }

            let baseImage = try captureViewAt2x(captureTarget, appearance: targetAppearance)
            let finalImage: CGImage
            if let sheet = window.attachedSheet,
               let sheetTarget = sheet.contentView?.superview ?? sheet.contentView {
                sheet.appearance = targetAppearance
                clearTextFieldChromeAndFocus(in: sheet)
                sheet.layoutIfNeeded()
                sheet.displayIfNeeded()
                let sheetImage = try captureViewAt2x(sheetTarget, appearance: targetAppearance)
                finalImage = try compositeSheet(
                    sheetImage,
                    over: baseImage,
                    isDark: tc.resolvedTheme == .dark
                )
            } else {
                finalImage = try flattenWindowCorners(
                    baseImage,
                    isDark: tc.resolvedTheme == .dark
                )
            }

            window.orderOut(nil)
            window.close()
            try EvidencePngEncoder.writeIndexedPNG(
                cgImage: finalImage,
                to: outputDir.appendingPathComponent(filename)
            )
        }
    }

    static func renderMenuBarPopover(filename: String, to outputDir: URL, theme: ThemePreference = .dark) throws {
        try autoreleasepool {
            let (vm, tc, ls) = EvidenceFixtures.makeBaseViewModel(theme: theme, locale: "zh-Hans")
            let targetAppearance = tc.resolvedTheme.nsAppearance
            NSApp.appearance = targetAppearance

            let popoverView = MenuBarPopoverView(
                viewModel: vm,
                themeController: tc,
                localeStore: ls,
                openMainWindow: {}
            )
            .environment(\.controlActiveState, .key)
            let hostingView = NSHostingView(rootView: popoverView)
            hostingView.translatesAutoresizingMaskIntoConstraints = false
            let fitting = hostingView.fittingSize
            let size = NSSize(width: max(288, fitting.width), height: max(300, fitting.height))

            let effectView = NSVisualEffectView(frame: NSRect(origin: .zero, size: size))
            effectView.material = .popover
            effectView.blendingMode = .withinWindow
            effectView.state = .active
            effectView.appearance = targetAppearance
            effectView.wantsLayer = true
            effectView.layer?.cornerRadius = 12
            effectView.layer?.masksToBounds = true

            effectView.addSubview(hostingView)
            NSLayoutConstraint.activate([
                hostingView.leadingAnchor.constraint(equalTo: effectView.leadingAnchor),
                hostingView.trailingAnchor.constraint(equalTo: effectView.trailingAnchor),
                hostingView.topAnchor.constraint(equalTo: effectView.topAnchor),
                hostingView.bottomAnchor.constraint(equalTo: effectView.bottomAnchor)
            ])

            let window = ActiveOffscreenWindow(
                contentRect: NSRect(origin: NSPoint(x: -16_000, y: -16_000), size: size),
                styleMask: [.borderless],
                backing: .buffered,
                defer: false
            )
            window.isOpaque = false
            window.backgroundColor = .clear
            window.appearance = targetAppearance
            window.isReleasedWhenClosed = false
            window.contentView = effectView
            window.orderBack(nil)

            pumpRunLoop(seconds: 0.25)
            effectView.layoutSubtreeIfNeeded()
            window.displayIfNeeded()

            let popoverImage = try captureViewAt2x(effectView, appearance: targetAppearance)
            let framedImage = try framePopover(popoverImage, isDark: tc.resolvedTheme == .dark)

            window.orderOut(nil)
            window.close()
            try EvidencePngEncoder.writeIndexedPNG(
                cgImage: framedImage,
                to: outputDir.appendingPathComponent(filename)
            )
        }
    }

    static func pumpRunLoop(seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
    }

    static func captureViewAt2x(_ view: NSView, appearance: NSAppearance?) throws -> CGImage {
        view.layoutSubtreeIfNeeded()
        let bounds = view.bounds
        let scale: CGFloat = 2.0
        let pixelW = max(1, Int((bounds.width * scale).rounded()))
        let pixelH = max(1, Int((bounds.height * scale).rounded()))
        guard let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: pixelW,
            pixelsHigh: pixelH,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0
        ) else {
            throw makeError(2, "Failed to allocate 2x bitmap")
        }
        rep.size = bounds.size
        if let appearance {
            appearance.performAsCurrentDrawingAppearance {
                view.cacheDisplay(in: bounds, to: rep)
            }
        } else {
            view.cacheDisplay(in: bounds, to: rep)
        }
        guard let cgImage = rep.cgImage else {
            throw makeError(3, "Failed to extract CGImage from bitmap")
        }
        return cgImage
    }

    static func flattenWindowCorners(_ image: CGImage, isDark: Bool) throws -> CGImage {
        let ctx = try makeRGBAContext(width: image.width, height: image.height)
        let bg = isDark
            ? CGColor(srgbRed: 10 / 255, green: 10 / 255, blue: 10 / 255, alpha: 1.0)
            : CGColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
        ctx.setFillColor(bg)
        ctx.fill(CGRect(x: 0, y: 0, width: image.width, height: image.height))
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return try finalizeContext(ctx)
    }

    private static func compositeSheet(
        _ sheetImage: CGImage,
        over baseImage: CGImage,
        isDark: Bool
    ) throws -> CGImage {
        let flatBase = try flattenWindowCorners(baseImage, isDark: isDark)
        let ctx = try makeRGBAContext(width: flatBase.width, height: flatBase.height)
        let fullRect = CGRect(x: 0, y: 0, width: flatBase.width, height: flatBase.height)
        ctx.draw(flatBase, in: fullRect)

        // Subtle macOS sheet scrim over parent window
        ctx.setFillColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: isDark ? 0.34 : 0.14))
        ctx.fill(fullRect)

        let sheetW = CGFloat(sheetImage.width)
        let sheetH = CGFloat(sheetImage.height)
        let sheetRect = CGRect(
            x: (CGFloat(flatBase.width) - sheetW) / 2.0,
            y: (CGFloat(flatBase.height) - sheetH) / 2.0,
            width: sheetW,
            height: sheetH
        )
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -12),
            blur: 32,
            color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.32)
        )
        let path = CGPath(roundedRect: sheetRect, cornerWidth: 24, cornerHeight: 24, transform: nil)
        ctx.addPath(path)
        ctx.setFillColor(
            isDark
                ? CGColor(srgbRed: 33 / 255, green: 33 / 255, blue: 33 / 255, alpha: 1.0)
                : CGColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
        )
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(path)
        ctx.clip()
        ctx.draw(sheetImage, in: sheetRect)
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(path)
        ctx.setStrokeColor(
            isDark
                ? CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.09)
                : CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.06)
        )
        ctx.setLineWidth(1.0)
        ctx.strokePath()
        ctx.restoreGState()

        return try finalizeContext(ctx)
    }

    private static func framePopover(_ popoverImage: CGImage, isDark: Bool) throws -> CGImage {
        let pad = 32
        let width = popoverImage.width + pad * 2
        let height = popoverImage.height + pad * 2
        let ctx = try makeRGBAContext(width: width, height: height)
        ctx.setFillColor(
            isDark
                ? CGColor(srgbRed: 10 / 255, green: 10 / 255, blue: 10 / 255, alpha: 1.0)
                : CGColor(srgbRed: 240 / 255, green: 240 / 255, blue: 240 / 255, alpha: 1.0)
        )
        ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))

        let rect = CGRect(x: pad, y: pad, width: popoverImage.width, height: popoverImage.height)
        let path = CGPath(roundedRect: rect, cornerWidth: 26, cornerHeight: 26, transform: nil)
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -10),
            blur: 28,
            color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.55)
        )
        ctx.addPath(path)
        ctx.setFillColor(CGColor(srgbRed: 33 / 255, green: 33 / 255, blue: 33 / 255, alpha: 1.0))
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(path)
        ctx.clip()
        ctx.draw(popoverImage, in: rect)
        ctx.restoreGState()

        // Crisp 1px (@2x = 0.5pt) glass rim around popover
        ctx.saveGState()
        ctx.addPath(path)
        ctx.setStrokeColor(CGColor(srgbRed: 1, green: 1, blue: 1, alpha: isDark ? 0.14 : 0.12))
        ctx.setLineWidth(1.5)
        ctx.strokePath()
        ctx.restoreGState()

        return try finalizeContext(ctx)
    }

    private static func makeRGBAContext(width: Int, height: Int) throws -> CGContext {
        let space = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: space,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            throw makeError(4, "Failed to create CGContext")
        }
        return ctx
    }

    private static func pageTitleKey(for page: AppPage) -> String {
        switch page {
        case .home: return "nav.home"
        case .connect: return "nav.nodes"
        case .rules: return "nav.rules"
        case .devices: return "nav.mesh"
        case .ai: return "nav.ai"
        case .logs: return "nav.logs"
        case .settings: return "nav.settings"
        }
    }

    private static func finalizeContext(_ ctx: CGContext) throws -> CGImage {
        guard let image = ctx.makeImage() else { throw makeError(5, "Failed to finalize CGImage") }
        return image
    }

    static func makeError(_ code: Int, _ message: String) -> NSError {
        NSError(domain: "EvidenceScreenshotExporter", code: code, userInfo: [NSLocalizedDescriptionKey: message])
    }
}

final class ActiveOffscreenWindow: NSWindow {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
    override var isKeyWindow: Bool { true }
    override var isMainWindow: Bool { true }
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
}
#endif
