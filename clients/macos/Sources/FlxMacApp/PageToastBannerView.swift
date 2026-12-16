// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Lightweight native macOS confirmation dialog helper (replaces bulky generic SwiftUI `.alert` modifiers).
@MainActor
enum CraftConfirmDialog {
    static func confirmDestructive(
        title: String,
        message: String,
        confirmTitle: String,
        cancelTitle: String
    ) -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = title
        alert.informativeText = message
        let confirmBtn = alert.addButton(withTitle: confirmTitle)
        confirmBtn.hasDestructiveAction = true
        alert.addButton(withTitle: cancelTitle)
        return alert.runModal() == .alertFirstButtonReturn
    }
}

/// Restrained top-floating page-scoped Toast notification following Lux UI Design tokens:
/// - Single 1px subtle border + soft elevation shadow
/// - Tone dot (emerald / amber / red / neutral) + crisp 1-2 line message + manual dismiss `×`
/// - Auto-dismisses after 5s and clears immediately on primary tab switch
struct PageToastBannerView: View {
    let toast: PageToast
    let palette: FlxCraftPalette
    let onDismiss: () -> Void

    @State private var isCloseHovered: Bool = false

    private var dotColor: Color {
        switch toast.tone {
        case .success: return palette.statusGreen
        case .warning: return palette.statusAmber
        case .error: return palette.statusRed
        case .info: return palette.accent
        }
    }

    var body: AnyView {
        FlxHStack(spacing: 8) {
            CraftStatusDot(color: dotColor, size: 6)

            flxText(toast.message, 12, .medium, palette.textPrimary)
                .flxLineLimit(2)
                .flxTextAlign(.leading)
                .flxFixed(horizontal: false, vertical: true)

            FlxBtn(action: onDismiss) {
                flxIcon("xmark", 10, .semibold, isCloseHovered ? palette.textPrimary : palette.textTertiary)
                    .flxFrame(width: 20, height: 20)
                    .craftBg(isCloseHovered ? palette.rowHoverFill : .clear, radius: 5)
            }
            .flxHover { isCloseHovered = $0 }
        }
        .flxPad(flxEdge(12, 8))
        .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 10, lineWidth: 0.75)
        .shadow(
            color: Color.black.opacity(palette.isDark ? 0.36 : 0.08),
            radius: 12,
            x: 0,
            y: 4
        )
        .flxFlexFrame(maxWidth: 420)
    }
}
