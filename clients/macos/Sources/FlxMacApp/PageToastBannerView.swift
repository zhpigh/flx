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

    var body: some View {
        HStack(spacing: 8) {
            CraftStatusDot(color: dotColor, size: 6)

            Text(toast.message)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(palette.textPrimary)
                .lineLimit(2)
                .multilineTextAlignment(.leading)
                .fixedSize(horizontal: false, vertical: true)

            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(isCloseHovered ? palette.textPrimary : palette.textTertiary)
                    .frame(width: 20, height: 20)
                    .background(
                        isCloseHovered ? palette.rowHoverFill : .clear,
                        in: RoundedRectangle(cornerRadius: 5, style: .continuous)
                    )
            }
            .buttonStyle(.plain)
            .onHover { isCloseHovered = $0 }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(palette.cardSurface, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(palette.cardBorder, lineWidth: 0.75)
        }
        .shadow(
            color: Color.black.opacity(palette.isDark ? 0.36 : 0.08),
            radius: 12,
            x: 0,
            y: 4
        )
        .frame(maxWidth: 420)
    }
}
