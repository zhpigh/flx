// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Lightweight native macOS confirmation dialog helper (replaces bulky generic SwiftUI `.alert` modifiers).
@MainActor
enum CraftConfirmDialog {
    static func confirmDestructive(title: String, message: String, confirmTitle: String, cancelTitle: String) -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = title
        alert.informativeText = message
        alert.addButton(withTitle: confirmTitle).hasDestructiveAction = true
        alert.addButton(withTitle: cancelTitle)
        return alert.runModal() == .alertFirstButtonReturn
    }
}

/// Logo-free monochrome capsule (1-line) / rounded (multi-line) Toast aligned with `flx-design.html`.
@MainActor @inline(never)
func PageToastBannerView(
    toast: PageToast,
    palette: FlxCraftPalette,
    onDismiss: @escaping () -> Void
) -> AnyView {
    let multi = toast.message.contains("\n") || toast.message.count > 28
    let r: CGFloat = multi ? 14 : 999
    let bg = Color(hex: palette.isDark ? 0x262626 : 0x1A1A1A)
    let bd = palette.isDark ? Color.white.opacity(0.16) : Color.clear
    return _flxTap(
        _flxShadow(
            flxText(toast.message, 12.5, .medium, Color(hex: 0xF5F5F5))
                .flxLineLimit(3)
                .flxTextAlign(.center)
                .flxPad(14, multi ? 9 : 7)
                .craftBoxSurface(fill: bg, border: bd, radius: r, lineWidth: palette.isDark ? 0.5 : 0)
                .flxFlexFrame(maxWidth: 420)
                .flxShapeRR(r),
            color: Color.black.opacity(palette.isDark ? 0.42 : 0.16),
            radius: 12,
            y: 4
        ),
        onDismiss
    )
}
