// SPDX-License-Identifier: Apache-2.0

import AppKit
import SwiftUI

/// Coordinates active pointer cursor ownership across overlapping or adjacent AppKit tracking areas
/// so a leaving view's `mouseExited` never clobbers a newly entered control's `.pointingHand`.
@MainActor
final class _FlxCursorRegistry {
    static weak var activeOwner: NSView?

    static func claim(_ view: NSView, cursor: NSCursor) {
        activeOwner = view
        cursor.set()
    }

    static func release(_ view: NSView) {
        guard activeOwner === view else { return }
        activeOwner = nil
        NSCursor.arrow.set()
    }
}

/// AppKit-backed `NSTrackingArea` + `resetCursorRects()` overlay that NEVER intercepts clicks
/// (`hitTest -> nil`) and reliably updates macOS pointer cursor inside SwiftUI `NSHostingView`.
final class _FlxCursorRectView: NSView {
    var cursor: NSCursor = .pointingHand
    var isEnabled: Bool = true
    private var trackingAreaRef: NSTrackingArea?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = trackingAreaRef {
            removeTrackingArea(existing)
            trackingAreaRef = nil
        }
        guard isEnabled else { return }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .mouseMoved, .cursorUpdate, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingAreaRef = area
    }

    override func resetCursorRects() {
        discardCursorRects()
        guard isEnabled, !bounds.isEmpty else { return }
        addCursorRect(bounds, cursor: cursor)
    }

    override func mouseEntered(with event: NSEvent) {
        guard isEnabled else { return }
        MainActor.assumeIsolated { _FlxCursorRegistry.claim(self, cursor: cursor) }
    }

    override func mouseMoved(with event: NSEvent) {
        guard isEnabled else { return }
        MainActor.assumeIsolated { _FlxCursorRegistry.claim(self, cursor: cursor) }
    }

    override func cursorUpdate(with event: NSEvent) {
        guard isEnabled else { return }
        MainActor.assumeIsolated { _FlxCursorRegistry.claim(self, cursor: cursor) }
    }

    override func mouseExited(with event: NSEvent) {
        MainActor.assumeIsolated { _FlxCursorRegistry.release(self) }
    }

    override func viewWillMove(toWindow newWindow: NSWindow?) {
        if newWindow == nil {
            MainActor.assumeIsolated { _FlxCursorRegistry.release(self) }
        }
        super.viewWillMove(toWindow: newWindow)
    }

    func apply(cursor: NSCursor, enabled: Bool) {
        let changed = (self.cursor !== cursor) || (self.isEnabled != enabled)
        self.cursor = cursor
        self.isEnabled = enabled
        if !enabled {
            MainActor.assumeIsolated { _FlxCursorRegistry.release(self) }
        }
        if changed {
            updateTrackingAreas()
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
        view.updateTrackingAreas()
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
    /// Attach a native AppKit tracking-area + cursor-rect pointer respecting SwiftUI `.disabled(...)`.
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
