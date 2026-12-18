// SPDX-License-Identifier: Apache-2.0

import SwiftUI

// Non-generic `@inline(never)` SwiftUI layout/modifier kernels operating on `AnyView`.
// Collapses hundreds of distinct `ModifiedContent<ConcreteTupleView, Modifier>` generic
// specializations into a single shared implementation per modifier with 100% identical rendering.

@inline(never)
func flxZList(alignment: Alignment = .center, _ items: [AnyView]) -> AnyView {
    AnyView(ZStack(alignment: alignment) {
        ForEach(0..<items.count, id: \.self) { idx in items[idx] }
    })
}

@inline(never)
func flxSpacer(_ minLength: CGFloat? = nil) -> AnyView {
    AnyView(Spacer(minLength: minLength))
}

@inline(never)
func flxVList(
    alignment: HorizontalAlignment = .center,
    spacing: CGFloat? = nil,
    _ items: [AnyView]
) -> AnyView {
    AnyView(VStack(alignment: alignment, spacing: spacing) {
        ForEach(0..<items.count, id: \.self) { idx in items[idx] }
    })
}

@inline(never)
func flxHList(
    alignment: VerticalAlignment = .center,
    spacing: CGFloat? = nil,
    _ items: [AnyView]
) -> AnyView {
    AnyView(HStack(alignment: alignment, spacing: spacing) {
        ForEach(0..<items.count, id: \.self) { idx in items[idx] }
    })
}

@inline(never)
func flxLazyVList(
    alignment: HorizontalAlignment = .center,
    spacing: CGFloat? = nil,
    _ items: [AnyView]
) -> AnyView {
    AnyView(LazyVStack(alignment: alignment, spacing: spacing) {
        ForEach(0..<items.count, id: \.self) { idx in items[idx] }
    })
}

@inline(never)
func _flxPad(_ v: AnyView, _ edges: Edge.Set, _ len: CGFloat) -> AnyView {
    AnyView(v.padding(edges, len))
}

@inline(never)
func _flxPadInsets(_ v: AnyView, _ insets: EdgeInsets) -> AnyView {
    AnyView(v.padding(insets))
}

@inline(never)
func _flxFrame(_ v: AnyView, _ w: CGFloat?, _ h: CGFloat?, _ align: Alignment) -> AnyView {
    AnyView(v.frame(width: w, height: h, alignment: align))
}

@inline(never)
func _flxFlexFrame(
    _ v: AnyView,
    _ minW: CGFloat?,
    _ maxW: CGFloat?,
    _ minH: CGFloat?,
    _ maxH: CGFloat?,
    _ align: Alignment
) -> AnyView {
    AnyView(v.frame(minWidth: minW, maxWidth: maxW, minHeight: minH, maxHeight: maxH, alignment: align))
}

@inline(never)
func _flxLineLimit(_ v: AnyView, _ limit: Int?, _ trunc: Text.TruncationMode) -> AnyView {
    AnyView(v.lineLimit(limit).truncationMode(trunc))
}

@inline(never)
func _flxFixed(_ v: AnyView, _ h: Bool, _ vert: Bool) -> AnyView {
    AnyView(v.fixedSize(horizontal: h, vertical: vert))
}

@inline(never)
func _flxOpacity(_ v: AnyView, _ alpha: Double) -> AnyView {
    AnyView(v.opacity(alpha))
}

@inline(never)
func _flxHelp(_ v: AnyView, _ text: String) -> AnyView {
    AnyView(v.help(text))
}

@inline(never)
func _flxHover(_ v: AnyView, _ perform: @escaping (Bool) -> Void) -> AnyView {
    AnyView(v.onHover(perform: perform))
}

@inline(never)
func _flxDisabled(_ v: AnyView, _ flag: Bool) -> AnyView {
    AnyView(v.disabled(flag))
}

@inline(never)
func _flxClip(_ v: AnyView) -> AnyView {
    AnyView(v.clipped())
}

@inline(never)
func _flxShapeRect(_ v: AnyView) -> AnyView {
    AnyView(v.contentShape(Rectangle()))
}

@inline(never)
func _flxShapeRR(_ v: AnyView, _ radius: CGFloat) -> AnyView {
    AnyView(v.contentShape(flxRR(radius)))
}

@inline(never)
func _flxFillBg(_ v: AnyView, _ color: Color) -> AnyView {
    AnyView(v.background(color))
}

@inline(never)
func _flxTextAlign(_ v: AnyView, _ align: TextAlignment) -> AnyView {
    AnyView(v.multilineTextAlignment(align))
}

@inline(never)
func _flxTrack(_ v: AnyView, _ tracking: CGFloat) -> AnyView {
    AnyView(v.tracking(tracking))
}

@inline(never)
func _flxPlainBtn(_ label: AnyView, action: @escaping () -> Void) -> AnyView {
    AnyView(Button(action: action) { label }.buttonStyle(.plain))
}

@inline(never)
func _flxPlainStyle(_ v: AnyView) -> AnyView {
    AnyView(v.buttonStyle(.plain))
}

@inline(never)
func _flxPlainTextField(_ v: AnyView) -> AnyView {
    AnyView(
        v.textFieldStyle(.plain)
            .background(Color.clear)
            .focusEffectDisabled()
    )
}

@inline(never)
func _flxBorderlessMenu(_ v: AnyView, hiddenIndicator: Bool) -> AnyView {
    if hiddenIndicator {
        return AnyView(v.menuStyle(.borderlessButton).menuIndicator(.hidden))
    }
    return AnyView(v.menuStyle(.borderlessButton))
}

@inline(never)
func _flxOnAppear(_ v: AnyView, _ perform: @escaping () -> Void) -> AnyView {
    AnyView(v.onAppear(perform: perform))
}

@inline(never)
func _flxFont(_ v: AnyView, _ font: Font) -> AnyView {
    AnyView(v.font(font))
}

@inline(never)
func _flxFg(_ v: AnyView, _ color: Color) -> AnyView {
    AnyView(v.foregroundColor(color))
}

@inline(never)
func _flxMonoDigit(_ v: AnyView) -> AnyView {
    AnyView(v.monospacedDigit())
}

@inline(never)
func _flxA11yLabel(_ v: AnyView, _ label: String) -> AnyView {
    label.isEmpty ? v : AnyView(v.accessibilityLabel(Text(label)))
}

@inline(never)
func _flxA11yToggle(_ v: AnyView, _ label: String, _ isOn: Bool) -> AnyView {
    let base = label.isEmpty ? v : AnyView(v.accessibilityLabel(Text(label)))
    return AnyView(base.accessibilityValue(Text(isOn ? "1" : "0")).accessibilityAddTraits(.isButton))
}

@MainActor @inline(never)
func flxTask(_ op: @escaping @MainActor () async -> Void) {
    Task { await op() }
}

@inline(never)
func flxScroll(
    _ axes: Axis.Set = .vertical,
    indicators: Bool = false,
    _ content: AnyView
) -> AnyView {
    AnyView(ScrollView(axes, showsIndicators: indicators) { content })
}

extension View {
    func flxPad(_ edges: Edge.Set = .all, _ length: CGFloat) -> AnyView { _flxPad(AnyView(self), edges, length) }
    func flxPad(_ length: CGFloat) -> AnyView { _flxPad(AnyView(self), .all, length) }
    func flxPad(_ insets: EdgeInsets) -> AnyView { _flxPadInsets(AnyView(self), insets) }
    func flxFrame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFrame(AnyView(self), width, height, alignment)
    }
    func flxFlexFrame(minWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFlexFrame(AnyView(self), minWidth, maxWidth, minHeight, maxHeight, alignment)
    }
    func flxLineLimit(_ limit: Int? = 1, trunc: Text.TruncationMode = .tail) -> AnyView { _flxLineLimit(AnyView(self), limit, trunc) }
    func flxFixed(horizontal: Bool = true, vertical: Bool = false) -> AnyView { _flxFixed(AnyView(self), horizontal, vertical) }
    func flxOpacity(_ alpha: Double) -> AnyView { _flxOpacity(AnyView(self), alpha) }
    func flxHelp(_ text: String) -> AnyView { _flxHelp(AnyView(self), text) }
    func flxHover(_ perform: @escaping (Bool) -> Void) -> AnyView { _flxHover(AnyView(self), perform) }
    func flxDisabled(_ flag: Bool) -> AnyView { _flxDisabled(AnyView(self), flag) }
    func flxClip() -> AnyView { _flxClip(AnyView(self)) }
    func flxShapeRect() -> AnyView { _flxShapeRect(AnyView(self)) }
    func flxShapeRR(_ radius: CGFloat) -> AnyView { _flxShapeRR(AnyView(self), radius) }
    func flxFillBg(_ color: Color) -> AnyView { _flxFillBg(AnyView(self), color) }
    func flxTextAlign(_ align: TextAlignment) -> AnyView { _flxTextAlign(AnyView(self), align) }
    func flxPlainButton(action: @escaping () -> Void) -> AnyView { _flxPlainBtn(AnyView(self), action: action) }
    func flxPlainStyle() -> AnyView { _flxPlainStyle(AnyView(self)) }
    func flxTrack(_ tracking: CGFloat) -> AnyView { _flxTrack(AnyView(self), tracking) }
    func flxPlainTextField() -> AnyView { _flxPlainTextField(AnyView(self)) }
    func flxBorderlessMenu(hiddenIndicator: Bool = false) -> AnyView { _flxBorderlessMenu(AnyView(self), hiddenIndicator: hiddenIndicator) }
    func flxOnAppear(_ perform: @escaping () -> Void) -> AnyView { _flxOnAppear(AnyView(self), perform) }
    func flxSetFont(_ font: Font) -> AnyView { _flxFont(AnyView(self), font) }
    func flxFg(_ color: Color) -> AnyView { _flxFg(AnyView(self), color) }
    func flxMonospacedDigit() -> AnyView { _flxMonoDigit(AnyView(self)) }
    func flxA11yLabel(_ label: String) -> AnyView { _flxA11yLabel(AnyView(self), label) }
    func flxA11yToggle(_ label: String, isOn: Bool) -> AnyView { _flxA11yToggle(AnyView(self), label, isOn) }
    @inline(__always) func flxAny() -> AnyView { AnyView(self) }
}

extension AnyView {
    @inline(__always) func flxPad(_ edges: Edge.Set = .all, _ length: CGFloat) -> AnyView { _flxPad(self, edges, length) }
    @inline(__always) func flxPad(_ length: CGFloat) -> AnyView { _flxPad(self, .all, length) }
    @inline(__always) func flxPad(_ insets: EdgeInsets) -> AnyView { _flxPadInsets(self, insets) }
    @inline(__always) func flxFrame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFrame(self, width, height, alignment)
    }
    @inline(__always) func flxFlexFrame(minWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFlexFrame(self, minWidth, maxWidth, minHeight, maxHeight, alignment)
    }
    @inline(__always) func flxLineLimit(_ limit: Int? = 1, trunc: Text.TruncationMode = .tail) -> AnyView { _flxLineLimit(self, limit, trunc) }
    @inline(__always) func flxFixed(horizontal: Bool = true, vertical: Bool = false) -> AnyView { _flxFixed(self, horizontal, vertical) }
    @inline(__always) func flxOpacity(_ alpha: Double) -> AnyView { _flxOpacity(self, alpha) }
    @inline(__always) func flxHelp(_ text: String) -> AnyView { _flxHelp(self, text) }
    @inline(__always) func flxHover(_ perform: @escaping (Bool) -> Void) -> AnyView { _flxHover(self, perform) }
    @inline(__always) func flxDisabled(_ flag: Bool) -> AnyView { _flxDisabled(self, flag) }
    @inline(__always) func flxClip() -> AnyView { _flxClip(self) }
    @inline(__always) func flxShapeRect() -> AnyView { _flxShapeRect(self) }
    @inline(__always) func flxShapeRR(_ radius: CGFloat) -> AnyView { _flxShapeRR(self, radius) }
    @inline(__always) func flxFillBg(_ color: Color) -> AnyView { _flxFillBg(self, color) }
    @inline(__always) func flxTextAlign(_ align: TextAlignment) -> AnyView { _flxTextAlign(self, align) }
    @inline(__always) func flxPlainButton(action: @escaping () -> Void) -> AnyView { _flxPlainBtn(self, action: action) }
    @inline(__always) func flxPlainStyle() -> AnyView { _flxPlainStyle(self) }
    @inline(__always) func flxTrack(_ tracking: CGFloat) -> AnyView { _flxTrack(self, tracking) }
    @inline(__always) func flxPlainTextField() -> AnyView { _flxPlainTextField(self) }
    @inline(__always) func flxBorderlessMenu(hiddenIndicator: Bool = false) -> AnyView { _flxBorderlessMenu(self, hiddenIndicator: hiddenIndicator) }
    @inline(__always) func flxOnAppear(_ perform: @escaping () -> Void) -> AnyView { _flxOnAppear(self, perform) }
    @inline(__always) func flxSetFont(_ font: Font) -> AnyView { _flxFont(self, font) }
    @inline(__always) func flxFg(_ color: Color) -> AnyView { _flxFg(self, color) }
    @inline(__always) func flxMonospacedDigit() -> AnyView { _flxMonoDigit(self) }
    @inline(__always) func flxA11yLabel(_ label: String) -> AnyView { _flxA11yLabel(self, label) }
    @inline(__always) func flxA11yToggle(_ label: String, isOn: Bool) -> AnyView { _flxA11yToggle(self, label, isOn) }
    @inline(__always) func flxAny() -> AnyView { self }
}
