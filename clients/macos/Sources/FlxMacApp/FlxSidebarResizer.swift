// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// `6pt`-wide interactive sidebar resizer straddling the hairline divider (`sb-resizer` in `flx-design.html`):
/// - Hover highlights `1pt` `borderStrong` + AppKit `.resizeLeftRight` cursor + localized tooltip
/// - Drag in `.global` coordinate space resizes smoothly without oscillation (collapses below `100pt` when allowed)
/// - Double-click resets cleanly to default width
struct FlxSidebarResizer: View {
    let palette: FlxCraftPalette
    let tooltip: String
    let isRTL: Bool
    let currentWidth: CGFloat
    let onDragStart: () -> CGFloat
    let onDragDelta: (_ startWidth: CGFloat, _ deltaX: CGFloat) -> Void
    let onDragEnd: () -> Void
    let onDoubleClickReset: () -> Void

    @Environment(\.displayScale) private var displayScale
    @State private var isHovered: Bool = false
    @State private var dragStartWidth: CGFloat? = nil

    var body: some View {
        let active = dragStartWidth != nil
        let px: CGFloat = 1.0 / max(displayScale, 1.0)
        let optical = flxHairlineOpticalScale(displayScale)
        let lineColor: Color = (active || isHovered)
            ? palette.borderStrong.opacity(optical)
            : palette.hairline.opacity(optical)
        let lineWidth: CGFloat = (active || isHovered) ? max(px, 1.0) : px
        ZStack {
            Rectangle()
                .fill(Color.clear)
                .frame(width: 6)
            Rectangle()
                .fill(lineColor)
                .frame(width: lineWidth)
        }
        .frame(width: 6)
        .frame(maxHeight: .infinity)
        .contentShape(Rectangle())
        .flxCursor(.resizeLeftRight)
        .onHover { hovering in
            isHovered = hovering
        }
        .highPriorityGesture(
            TapGesture(count: 2).onEnded {
                dragStartWidth = nil
                onDoubleClickReset()
            }
        )
        .gesture(
            DragGesture(minimumDistance: 2, coordinateSpace: .global)
                .onChanged { value in
                    let start: CGFloat
                    if let existing = dragStartWidth {
                        start = existing
                    } else {
                        start = onDragStart()
                        dragStartWidth = start
                    }
                    NSCursor.resizeLeftRight.set()
                    onDragDelta(start, value.translation.width)
                }
                .onEnded { _ in
                    dragStartWidth = nil
                    onDragEnd()
                }
        )
        .padding(.horizontal, -3)
        .zIndex(25)
        .help(Text(verbatim: tooltip))
        .id(tooltip)
        .accessibilityLabel(tooltip)
    }
}

/// View-scoped AppKit local event monitor for mouse scroll-wheel zoom, two-finger pan,
/// and trackpad pinch magnification strictly inside the Topology canvas bounds (ZERO global monitors).
struct FlxTopoWheelMonitor: NSViewRepresentable {
    let onWheelZoom: (CGFloat) -> Void
    let onWheelPan: (CGSize) -> Void
    let onMagnify: (CGFloat) -> Void

    func makeNSView(context: Context) -> _FlxTopoWheelHostView {
        let view = _FlxTopoWheelHostView()
        view.onWheelZoom = onWheelZoom
        view.onWheelPan = onWheelPan
        view.onMagnify = onMagnify
        return view
    }

    func updateNSView(_ nsView: _FlxTopoWheelHostView, context: Context) {
        nsView.onWheelZoom = onWheelZoom
        nsView.onWheelPan = onWheelPan
        nsView.onMagnify = onMagnify
    }
}

final class _FlxTopoWheelHostView: NSView {
    var onWheelZoom: ((CGFloat) -> Void)?
    var onWheelPan: ((CGSize) -> Void)?
    var onMagnify: ((CGFloat) -> Void)?
    private var localMonitor: Any?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        removeMonitor()
        guard window != nil else { return }
        localMonitor = NSEvent.addLocalMonitorForEvents(matching: [.scrollWheel, .magnify]) { [weak self] event in
            guard let self, let win = self.window, event.window === win else { return event }
            let localPt = self.convert(event.locationInWindow, from: nil)
            guard self.bounds.contains(localPt) else { return event }
            if event.type == .magnify {
                let mag = event.magnification
                MainActor.assumeIsolated { self.onMagnify?(mag) }
                return nil
            }
            if event.type == .scrollWheel {
                let dx = event.scrollingDeltaX
                let dy = event.scrollingDeltaY
                let isZoomModifier = event.modifierFlags.contains(.command) || event.modifierFlags.contains(.control)
                if isZoomModifier || abs(dx) < 2.0 {
                    let zoomDelta: CGFloat = event.hasPreciseScrollingDeltas ? -dy : -dy * 12.0
                    MainActor.assumeIsolated { self.onWheelZoom?(zoomDelta) }
                } else {
                    MainActor.assumeIsolated { self.onWheelPan?(CGSize(width: dx, height: dy)) }
                }
                return nil
            }
            return event
        }
    }

    override func viewWillMove(toWindow newWindow: NSWindow?) {
        if newWindow == nil { removeMonitor() }
        super.viewWillMove(toWindow: newWindow)
    }

    deinit {
        if let localMonitor { NSEvent.removeMonitor(localMonitor) }
    }

    private func removeMonitor() {
        if let localMonitor {
            NSEvent.removeMonitor(localMonitor)
            self.localMonitor = nil
        }
    }
}

/// Invisible top-bar window drag bridge so dragging empty titlebar pixels over full-bleed canvases
/// moves the NSWindow smoothly even while `isMovableByWindowBackground = false`.
struct FlxWindowTitlebarDragStrip: NSViewRepresentable {
    func makeNSView(context: Context) -> _FlxTitlebarDragView { _FlxTitlebarDragView() }
    func updateNSView(_ nsView: _FlxTitlebarDragView, context: Context) {}
}

final class _FlxTitlebarDragView: NSView {
    override func mouseDown(with event: NSEvent) {
        window?.performDrag(with: event)
    }
}

/// Shared unified `Esc` handler for `MainControlWindow` (dismisses command palette, modals, sheets, or pushed Settings).
@MainActor @inline(never)
func flxHandleMainEscapeKey(_ vm: AppViewModel) {
    if vm.icebergState.isCommandPalettePresented { vm.closeCommandPalette() }
    else if vm.icebergState.activeConfirmPrompt != nil { vm.cancelIcebergModal() }
    else if vm.permissionCenter.activePrePrompt != nil { vm.permissionCenter.dismissPrePrompt() }
    else if vm.isAddSheetPresented { vm.isAddSheetPresented = false }
    else if vm.isSubManagerSheetPresented { vm.isSubManagerSheetPresented = false }
    else if vm.isAddRuleSheetPresented { vm.isAddRuleSheetPresented = false }
    else if vm.isPairSheetPresented { vm.isPairSheetPresented = false }
    else if vm.wave3031.isFeedbackSheetPresented { vm.wave3031.isFeedbackSheetPresented = false }
    else if vm.wave3031.isGroupSheetPresented { vm.wave3031.isGroupSheetPresented = false }
    else if vm.wave3031.isNewCircleSheetPresented { vm.wave3031.isNewCircleSheetPresented = false }
    else if vm.v1State.isRuleDbSheetPresented { vm.v1State.isRuleDbSheetPresented = false; vm.v1State.notifyChange() }
    else if vm.v1State.isNodeModalPresented { vm.v1State.isNodeModalPresented = false; vm.v1State.notifyChange() }
    else if vm.v1State.isSubModalPresented { vm.v1State.isSubModalPresented = false; vm.v1State.notifyChange() }
    else if vm.v1State.isDeviceEditSheetPresented { vm.v1State.isDeviceEditSheetPresented = false; vm.v1State.notifyChange() }
    else if vm.v1State.isSettingsPushed { vm.closePushedSettings() }
}

@MainActor @inline(never)
func flxMainSidebarResizer(
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    width: Binding<CGFloat>,
    collapsed: Binding<Bool>
) -> AnyView {
    let isRTL = localeStore.direction == .rtl
    return AnyView(FlxSidebarResizer(
        palette: palette,
        tooltip: V1Copy.t(localeStore, "拖动调整侧边栏宽度（双击重置）"),
        isRTL: isRTL,
        currentWidth: collapsed.wrappedValue ? FlxSidebarLayoutStore.collapsedWidth : width.wrappedValue,
        onDragStart: { collapsed.wrappedValue ? FlxSidebarLayoutStore.collapsedWidth : width.wrappedValue },
        onDragDelta: { startW, deltaX in
            let next = FlxSidebarLayoutStore.computeDrag(
                startWidth: startW, deltaX: deltaX, isRTL: isRTL,
                allowCollapse: true, fallbackExpandedWidth: width.wrappedValue
            )
            collapsed.wrappedValue = next.collapsed
            width.wrappedValue = next.width
        },
        onDragEnd: {
            FlxSidebarLayoutStore.saveMainWidth(width.wrappedValue)
            FlxSidebarLayoutStore.saveMainCollapsed(collapsed.wrappedValue)
        },
        onDoubleClickReset: {
            withAnimation(.easeInOut(duration: 0.16)) {
                let reset = FlxSidebarLayoutStore.resetMain()
                width.wrappedValue = reset.width
                collapsed.wrappedValue = reset.collapsed
            }
        }
    ))
}

@MainActor @inline(never)
func flxSettingsSidebarResizer(
    palette: FlxCraftPalette,
    localeStore: GlobalLocaleStore,
    width: Binding<CGFloat>
) -> AnyView {
    let isRTL = localeStore.direction == .rtl
    return AnyView(FlxSidebarResizer(
        palette: palette,
        tooltip: V1Copy.t(localeStore, "拖动调整侧边栏宽度（双击重置）"),
        isRTL: isRTL,
        currentWidth: width.wrappedValue,
        onDragStart: { width.wrappedValue },
        onDragDelta: { startW, deltaX in
            width.wrappedValue = FlxSidebarLayoutStore.computeDrag(
                startWidth: startW, deltaX: deltaX, isRTL: isRTL,
                allowCollapse: false, fallbackExpandedWidth: width.wrappedValue
            ).width
        },
        onDragEnd: { FlxSidebarLayoutStore.saveSettingsWidth(width.wrappedValue) },
        onDoubleClickReset: {
            withAnimation(.easeInOut(duration: 0.16)) {
                width.wrappedValue = FlxSidebarLayoutStore.resetSettings(isRTL: isRTL)
            }
        }
    ))
}
