// SPDX-License-Identifier: Apache-2.0

import AppKit
import SwiftUI

/// AppKit-backed cursor-rect overlay that NEVER intercepts mouse clicks (`hitTest -> nil`)
/// and NEVER corrupts the global `NSCursor` push/pop stack on nested hover, scroll, or window exit.
final class _FlxCursorRectView: NSView {
    var cursor: NSCursor = .pointingHand
    var isEnabled: Bool = true

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func resetCursorRects() {
        discardCursorRects()
        guard isEnabled, !bounds.isEmpty else { return }
        addCursorRect(bounds, cursor: cursor)
    }

    func apply(cursor: NSCursor, enabled: Bool) {
        let changed = (self.cursor !== cursor) || (self.isEnabled != enabled)
        self.cursor = cursor
        self.isEnabled = enabled
        if changed {
            window?.invalidateCursorRects(for: self)
        }
    }
}

private struct _FlxCursorOverlay: NSViewRepresentable {
    @Environment(\.isEnabled) private var envEnabled
    let cursor: NSCursor
    let enabled: Bool

    func makeNSView(context: Context) -> _FlxCursorRectView {
        let view = _FlxCursorRectView(frame: .zero)
        view.cursor = cursor
        view.isEnabled = enabled && envEnabled
        return view
    }

    func updateNSView(_ nsView: _FlxCursorRectView, context: Context) {
        nsView.apply(cursor: cursor, enabled: enabled && envEnabled)
    }
}

@inline(never)
func _flxCursor(_ v: AnyView, _ cursor: NSCursor, _ enabled: Bool) -> AnyView {
    AnyView(v.overlay(_FlxCursorOverlay(cursor: cursor, enabled: enabled).allowsHitTesting(false)))
}

extension View {
    /// Attach a native AppKit cursor rect (`.pointingHand` by default) respecting SwiftUI `.disabled(...)`.
    func flxCursor(_ cursor: NSCursor = .pointingHand, enabled: Bool = true) -> AnyView {
        _flxCursor(AnyView(self), cursor, enabled)
    }
}

extension AnyView {
    @inline(__always)
    func flxCursor(_ cursor: NSCursor = .pointingHand, enabled: Bool = true) -> AnyView {
        _flxCursor(self, cursor, enabled)
    }
}
