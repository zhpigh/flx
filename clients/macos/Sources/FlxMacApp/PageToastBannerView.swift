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

/// Restrained top-floating page-scoped Toast notification following Lux UI Design tokens.
@MainActor @inline(never)
func PageToastBannerView(
    toast: PageToast,
    palette: FlxCraftPalette,
    onDismiss: @escaping () -> Void
) -> AnyView {
    let dotColor: Color
    switch toast.tone {
    case .success: dotColor = palette.statusGreen
    case .warning: dotColor = palette.statusAmber
    case .error: dotColor = palette.statusRed
    case .info: dotColor = palette.accent
    }
    return _flxIntState(0) { st in
        let isCloseHovered = st.wrappedValue != 0
        return flxH3(8, CraftStatusDot(color: dotColor), palette.t(toast.message, _fs(24, 1, 21)).flxLineLimit(2).flxTextAlign(.leading).flxWrap(), _flxPlainBtn(
                flxIcon("xmark", 10, .semibold, isCloseHovered ? palette.textPrimary : palette.textTertiary)
                    .flxFrame(width: 20, height: 20).craftBg(isCloseHovered ? palette.rowHoverFill : .clear, radius: 5),
                action: onDismiss
            ).flxHover { _flxSetBit(st, 1, $0) })
        .flxPad(12, 8)
        .craftBoxSurface(fill: palette.cardSurface, border: palette.cardBorder, radius: 10, lineWidth: 0.75)
        .flxShadow(color: Color.black.opacity(palette.isDark ? 0.36 : 0.08), radius: 12, y: 4)
        .flxFlexFrame(maxWidth: 420)
    }
}
