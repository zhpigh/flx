// SPDX-License-Identifier: Apache-2.0

import SwiftUI

// Non-generic `@inline(never)` SwiftUI layout/modifier kernels operating on `AnyView`.
// Collapses hundreds of distinct `ModifiedContent<ConcreteTupleView, Modifier>` generic
// specializations into a single shared implementation per modifier with 100% identical rendering.

enum FlxSlot {
    case empty
    case one(AnyView)
    case many([FlxSlot])
}

@inline(never)
private func _flxAppendSlots(_ slots: [FlxSlot], into out: inout [AnyView?]) {
    for slot in slots {
        switch slot {
        case .empty:
            out.append(nil)
        case .one(let view):
            out.append(view)
        case .many(let nested):
            _flxAppendSlots(nested, into: &out)
        }
    }
}

@inline(never)
private func _flxFlatten(_ root: FlxSlot) -> [AnyView?] {
    switch root {
    case .empty:
        return [nil]
    case .one(let view):
        return [view]
    case .many(let slots):
        var out: [AnyView?] = []
        out.reserveCapacity(slots.count)
        _flxAppendSlots(slots, into: &out)
        return out
    }
}

@resultBuilder
enum FlxAnyViewBuilder {
    static func buildBlock() -> FlxSlot { .empty }
    static func buildBlock(_ s: FlxSlot) -> FlxSlot { s }
    @inline(never) static func buildBlock(_ parts: FlxSlot...) -> FlxSlot { .many(parts) }
    static func buildExpression<V: View>(_ v: V) -> FlxSlot { .one(AnyView(v)) }
    static func buildExpression(_ v: AnyView) -> FlxSlot { .one(v) }
    @inline(never) static func buildExpression(_ v: Text) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: Spacer) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: Color) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: CraftStatusDot) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: CraftBorderedButton) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: CraftPrimaryButton) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: CraftToggleSwitch) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: CraftProtocolBadge) -> FlxSlot { .one(AnyView(v)) }
    @inline(never) static func buildExpression(_ v: SignalStrengthBars) -> FlxSlot { .one(AnyView(v)) }
    static func buildOptional(_ part: FlxSlot?) -> FlxSlot { part ?? .empty }
    static func buildEither(first: FlxSlot) -> FlxSlot { first }
    static func buildEither(second: FlxSlot) -> FlxSlot { second }
    static func buildArray(_ parts: [FlxSlot]) -> FlxSlot { .many(parts) }
    static func buildLimitedAvailability(_ part: FlxSlot) -> FlxSlot { part }
}

@inline(never)
func _flxVStack(_ alignment: HorizontalAlignment, _ spacing: CGFloat?, _ root: FlxSlot) -> AnyView {
    let items = _flxFlatten(root)
    return AnyView(VStack(alignment: alignment, spacing: spacing) {
        ForEach(0..<items.count, id: \.self) { idx in
            if let item = items[idx] { item }
        }
    })
}

@inline(never)
func _flxHStack(_ alignment: VerticalAlignment, _ spacing: CGFloat?, _ root: FlxSlot) -> AnyView {
    let items = _flxFlatten(root)
    return AnyView(HStack(alignment: alignment, spacing: spacing) {
        ForEach(0..<items.count, id: \.self) { idx in
            if let item = items[idx] { item }
        }
    })
}

@inline(never)
func _flxZStack(_ alignment: Alignment, _ root: FlxSlot) -> AnyView {
    let items = _flxFlatten(root)
    return AnyView(ZStack(alignment: alignment) {
        ForEach(0..<items.count, id: \.self) { idx in
            if let item = items[idx] { item }
        }
    })
}

@inline(__always)
func FlxVStack(
    alignment: HorizontalAlignment = .center,
    spacing: CGFloat? = nil,
    @FlxAnyViewBuilder content: () -> FlxSlot
) -> AnyView {
    _flxVStack(alignment, spacing, content())
}

@inline(__always)
func FlxHStack(
    alignment: VerticalAlignment = .center,
    spacing: CGFloat? = nil,
    @FlxAnyViewBuilder content: () -> FlxSlot
) -> AnyView {
    _flxHStack(alignment, spacing, content())
}

@inline(__always)
func FlxZStack(
    alignment: Alignment = .center,
    @FlxAnyViewBuilder content: () -> FlxSlot
) -> AnyView {
    _flxZStack(alignment, content())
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

@inline(__always)
func flxErase<V: View>(@ViewBuilder _ content: () -> V) -> AnyView {
    AnyView(content())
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
private func _flxSlotToView(_ root: FlxSlot) -> AnyView {
    let items = _flxFlatten(root)
    if items.count == 1 { return items[0] ?? AnyView(EmptyView()) }
    return AnyView(VStack(spacing: 0) {
        ForEach(0..<items.count, id: \.self) { idx in
            if let v = items[idx] { v }
        }
    })
}

@inline(__always)
func FlxBtn(
    action: @escaping () -> Void,
    @FlxAnyViewBuilder label: () -> FlxSlot
) -> AnyView {
    _flxPlainBtn(_flxSlotToView(label()), action: action)
}

@inline(__always)
func FlxScroll(
    _ axes: Axis.Set = .vertical,
    showsIndicators: Bool = false,
    @FlxAnyViewBuilder content: () -> FlxSlot
) -> AnyView {
    flxScroll(axes, indicators: showsIndicators, _flxSlotToView(content()))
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
    @inline(__always) func flxAny() -> AnyView { self }
}
