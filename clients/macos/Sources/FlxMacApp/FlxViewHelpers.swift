// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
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
func flxSpacer() -> AnyView { AnyView(Spacer()) }

@inline(never)
func flxSpacer(_ minLength: CGFloat) -> AnyView { AnyView(Spacer(minLength: minLength)) }

@inline(never)
func flxSpacer(_ minLength: CGFloat?) -> AnyView { AnyView(Spacer(minLength: minLength)) }

@inline(never)
func flxVL(_ spacing: CGFloat, _ items: [AnyView]) -> AnyView {
    flxVList(alignment: .leading, spacing: spacing, items)
}

@inline(never)
func flxHL(_ spacing: CGFloat, _ items: [AnyView]) -> AnyView {
    flxHList(alignment: .center, spacing: spacing, items)
}

@inline(never) func flxH2(_ s: CGFloat, _ a: AnyView, _ b: AnyView) -> AnyView { AnyView(HStack(alignment: .center, spacing: s) { a; b }) }
@inline(never) func flxH3(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView) -> AnyView { AnyView(HStack(alignment: .center, spacing: s) { a; b; c }) }
@inline(never) func flxH4(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView, _ d: AnyView) -> AnyView { AnyView(HStack(alignment: .center, spacing: s) { a; b; c; d }) }
@inline(never) func flxH5(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView, _ d: AnyView, _ e: AnyView) -> AnyView { AnyView(HStack(alignment: .center, spacing: s) { a; b; c; d; e }) }
@inline(never) func flxSp2(_ s: CGFloat, _ a: AnyView, _ b: AnyView) -> AnyView { AnyView(HStack(alignment: .center, spacing: s) { a; Spacer(); b }) }
@inline(never) func flxV2(_ s: CGFloat, _ a: AnyView, _ b: AnyView) -> AnyView { AnyView(VStack(alignment: .leading, spacing: s) { a; b }) }
@inline(never) func flxV3(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView) -> AnyView { AnyView(VStack(alignment: .leading, spacing: s) { a; b; c }) }
@inline(never) func flxV4(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView, _ d: AnyView) -> AnyView { AnyView(VStack(alignment: .leading, spacing: s) { a; b; c; d }) }
@inline(never) func flxV5(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView, _ d: AnyView, _ e: AnyView) -> AnyView { AnyView(VStack(alignment: .leading, spacing: s) { a; b; c; d; e }) }
@inline(never) func flxVC2(_ s: CGFloat, _ a: AnyView, _ b: AnyView) -> AnyView { AnyView(VStack(alignment: .center, spacing: s) { a; b }) }
@inline(never) func flxVC3(_ s: CGFloat, _ a: AnyView, _ b: AnyView, _ c: AnyView) -> AnyView { AnyView(VStack(alignment: .center, spacing: s) { a; b; c }) }

@inline(never)
func flxVC(_ spacing: CGFloat, _ items: [AnyView]) -> AnyView {
    flxVList(alignment: .center, spacing: spacing, items)
}

@MainActor @inline(never)
func flxUi(_ loc: GlobalLocaleStore, _ key: String, _ size: CGFloat, _ weight: Font.Weight, _ color: Color) -> AnyView {
    flxText(loc.ui(key), size, weight, color)
}

@inline(never)
func flxVList(spacing: CGFloat, _ items: [AnyView]) -> AnyView {
    flxVList(alignment: .center, spacing: spacing, items)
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
func flxHList(spacing: CGFloat, _ items: [AnyView]) -> AnyView {
    flxHList(alignment: .center, spacing: spacing, items)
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

@inline(never) func _flxPad(_ v: AnyView, _ edges: Edge.Set, _ len: CGFloat) -> AnyView { AnyView(v.padding(edges, len)) }
@inline(never) func _flxPadInsets(_ v: AnyView, _ insets: EdgeInsets) -> AnyView { AnyView(v.padding(insets)) }
@inline(never) func _flxFrame(_ v: AnyView, _ w: CGFloat?, _ h: CGFloat?, _ align: Alignment) -> AnyView { AnyView(v.frame(width: w, height: h, alignment: align)) }
@inline(never) func _flxFlexFrame(_ v: AnyView, _ minW: CGFloat?, _ maxW: CGFloat?, _ minH: CGFloat?, _ maxH: CGFloat?, _ align: Alignment) -> AnyView {
    AnyView(v.frame(minWidth: minW, maxWidth: maxW, minHeight: minH, maxHeight: maxH, alignment: align))
}
@inline(never) func _flxLineLimit(_ v: AnyView, _ limit: Int?, _ trunc: Text.TruncationMode) -> AnyView { AnyView(v.lineLimit(limit).truncationMode(trunc)) }
@inline(never) func _flxFixed(_ v: AnyView, _ h: Bool, _ vert: Bool) -> AnyView { AnyView(v.fixedSize(horizontal: h, vertical: vert)) }
@inline(never) func _flxOpacity(_ v: AnyView, _ alpha: Double) -> AnyView { AnyView(v.opacity(alpha)) }
@inline(never) func _flxHelp(_ v: AnyView, _ text: String) -> AnyView { text.isEmpty ? v : AnyView(v.help(Text(verbatim: text)).id(text)) }
@inline(never) func _flxHover(_ v: AnyView, _ perform: @escaping (Bool) -> Void) -> AnyView { AnyView(v.onHover(perform: perform)) }
@inline(never) func _flxDisabled(_ v: AnyView, _ flag: Bool) -> AnyView { AnyView(v.disabled(flag)) }
@inline(never) func _flxClip(_ v: AnyView) -> AnyView { AnyView(v.clipped()) }
@inline(never) func _flxShapeRect(_ v: AnyView) -> AnyView { AnyView(v.contentShape(Rectangle())) }
@inline(never) func _flxShapeRR(_ v: AnyView, _ radius: CGFloat) -> AnyView { AnyView(v.contentShape(flxRR(radius))) }
@inline(never) func _flxFillBg(_ v: AnyView, _ color: Color) -> AnyView { AnyView(v.background(color)) }
@inline(never) func _flxTextAlign(_ v: AnyView, _ align: TextAlignment) -> AnyView { AnyView(v.multilineTextAlignment(align)) }
@inline(never) func _flxTrack(_ v: AnyView, _ tracking: CGFloat) -> AnyView { AnyView(v.tracking(tracking)) }
@inline(never) func _flxPlainBtn(_ label: AnyView, action: @escaping () -> Void) -> AnyView { AnyView(Button(action: action) { label }.buttonStyle(.plain)).flxCursor(.pointingHand) }
@inline(never) func _flxPlainStyle(_ v: AnyView) -> AnyView { AnyView(v.buttonStyle(.plain)) }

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
func _flxSheet(_ v: AnyView, isPresented: Binding<Bool>, onDismiss: (() -> Void)? = nil, _ content: @escaping () -> AnyView) -> AnyView {
    AnyView(v.sheet(isPresented: isPresented, onDismiss: onDismiss, content: content))
}

@inline(never)
func _flxOverlay(_ v: AnyView, alignment: Alignment = .center, _ overlay: AnyView) -> AnyView {
    AnyView(v.overlay(alignment: alignment) { overlay })
}

@inline(never)
func _flxShadow(_ v: AnyView, color: Color, radius: CGFloat, y: CGFloat) -> AnyView {
    AnyView(v.shadow(color: color, radius: radius, x: 0, y: y))
}

@inline(never)
func _flxTap(_ v: AnyView, _ perform: @escaping () -> Void) -> AnyView {
    AnyView(v.onTapGesture(perform: perform)).flxCursor(.pointingHand)
}

@inline(never)
func flxModalBackdrop(_ card: AnyView, isDark: Bool, onDismiss: @escaping () -> Void) -> AnyView {
    flxZList(alignment: .center, [
        AnyView(Color.black.opacity(isDark ? 0.38 : 0.12).flxFill().onTapGesture(perform: onDismiss)),
        card
    ])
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

@inline(__always)
func flxTask(_ op: @escaping @MainActor () async -> Void) {
    _flxRunTask(op)
}

@MainActor @inline(never)
func _flxPlainTask(_ label: AnyView, _ op: @escaping @MainActor () async -> Void) -> AnyView {
    _flxPlainBtn(label) { flxTask(op) }
}

@MainActor @inline(never)
func _flxOnAppearTask(_ v: AnyView, _ op: @escaping @MainActor () async -> Void) -> AnyView {
    _flxOnAppear(v) { flxTask(op) }
}

@inline(never)
func flxScroll(
    _ axes: Axis.Set = .vertical,
    indicators: Bool = false,
    _ content: AnyView
) -> AnyView {
    AnyView(ScrollView(axes, showsIndicators: indicators) { content })
}

private struct _FlxIntBoxView: View {
    @State private var v: Int
    let build: @MainActor (Binding<Int>) -> AnyView
    init(_ initial: Int, _ build: @escaping @MainActor (Binding<Int>) -> AnyView) {
        _v = State(initialValue: initial)
        self.build = build
    }
    var body: AnyView { build($v) }
}

@MainActor @inline(never)
func _flxIntState(_ initial: Int = 0, _ build: @escaping @MainActor (Binding<Int>) -> AnyView) -> AnyView {
    AnyView(_FlxIntBoxView(initial, build))
}

struct _FlxBag {
    var i: Int = 0
    var s0: String = ""
    var s1: String = ""
    var s2: String = ""
    var s3: String = ""
    var set: Set<String> = []
}

private struct _FlxBagBoxView: View {
    @State private var b: _FlxBag
    let build: @MainActor (Binding<_FlxBag>) -> AnyView
    init(_ initial: _FlxBag, _ build: @escaping @MainActor (Binding<_FlxBag>) -> AnyView) {
        _b = State(initialValue: initial); self.build = build
    }
    var body: AnyView { build($b) }
}

@MainActor @inline(never)
func _flxBagState(
    _ initial: _FlxBag = _FlxBag(),
    fileID: String = #fileID,
    line: Int = #line,
    _ build: @escaping @MainActor (Binding<_FlxBag>) -> AnyView
) -> AnyView {
    AnyView(_FlxBagBoxView(initial, build).id("\(fileID):\(line)"))
}

@MainActor @inline(never)
func flxGeo(_ build: @escaping (CGSize) -> AnyView) -> AnyView {
    AnyView(GeometryReader { geo in build(geo.size) })
}

@MainActor @inline(never)
func _flxHoverState(_ build: @escaping @MainActor (Bool) -> AnyView) -> AnyView {
    _flxIntState(0) { st in
        build(st.wrappedValue != 0).flxHover { st.wrappedValue = $0 ? 1 : 0 }
    }
}

@inline(__always)
func _flxSetBit(_ st: Binding<Int>, _ mask: Int, _ on: Bool) {
    let cur = st.wrappedValue
    let next = on ? (cur | mask) : (cur & ~mask)
    if next != cur { st.wrappedValue = next }
}

extension View {
    func flxPad(_ edges: Edge.Set = .all, _ length: CGFloat) -> AnyView { _flxPad(AnyView(self), edges, length) }
    func flxPad(_ length: CGFloat) -> AnyView { _flxPadAll(AnyView(self), length) }
    func flxPadH(_ length: CGFloat) -> AnyView { _flxPadH(AnyView(self), length) }
    func flxPad(_ h: CGFloat, _ v: CGFloat) -> AnyView { _flxPadHV(AnyView(self), h, v) }
    func flxPad(_ insets: EdgeInsets) -> AnyView { _flxPadInsets(AnyView(self), insets) }
    func flxFrame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFrame(AnyView(self), width, height, alignment)
    }
    func flxFlexFrame(minWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFlexFrame(AnyView(self), minWidth, maxWidth, minHeight, maxHeight, alignment)
    }
    func flxFillWLead() -> AnyView { _flxFillWLead(AnyView(self)) }
    func flxFill() -> AnyView { _flxFill(AnyView(self)) }
    func flxLineLimit(_ limit: Int? = 1, trunc: Text.TruncationMode = .tail) -> AnyView { _flxLineLimit(AnyView(self), limit, trunc) }
    func flxFixed(horizontal: Bool = true, vertical: Bool = false) -> AnyView { _flxFixed(AnyView(self), horizontal, vertical) }
    func flxWrap() -> AnyView { _flxWrap(AnyView(self)) }
    func flxNoWrap() -> AnyView { _flxNoWrap(AnyView(self)) }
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
    @MainActor func flxPlainTask(_ op: @escaping @MainActor () async -> Void) -> AnyView { _flxPlainTask(AnyView(self), op) }
    func flxPlainStyle() -> AnyView { _flxPlainStyle(AnyView(self)) }
    func flxTrack(_ tracking: CGFloat) -> AnyView { _flxTrack(AnyView(self), tracking) }
    func flxPlainTextField() -> AnyView { _flxPlainTextField(AnyView(self)) }
    func flxBorderlessMenu(hiddenIndicator: Bool = false) -> AnyView { _flxBorderlessMenu(AnyView(self), hiddenIndicator: hiddenIndicator) }
    func flxOnAppear(_ perform: @escaping () -> Void) -> AnyView { _flxOnAppear(AnyView(self), perform) }
    @MainActor func flxOnAppearTask(_ op: @escaping @MainActor () async -> Void) -> AnyView { _flxOnAppearTask(AnyView(self), op) }
    func flxSetFont(_ font: Font) -> AnyView { _flxFont(AnyView(self), font) }
    func flxFg(_ color: Color) -> AnyView { _flxFg(AnyView(self), color) }
    func flxMonospacedDigit() -> AnyView { _flxMonoDigit(AnyView(self)) }
    func flxA11yLabel(_ label: String) -> AnyView { _flxA11yLabel(AnyView(self), label) }
    func flxA11yToggle(_ label: String, isOn: Bool) -> AnyView { _flxA11yToggle(AnyView(self), label, isOn) }
    @inline(__always) func flxAny() -> AnyView { AnyView(self) }
}

@inline(never) func _flxPadAll(_ v: AnyView, _ len: CGFloat) -> AnyView { _flxPad(v, .all, len) }
@inline(never) func _flxPadH(_ v: AnyView, _ len: CGFloat) -> AnyView { _flxPad(v, .horizontal, len) }
@inline(never) func _flxPadHV(_ v: AnyView, _ h: CGFloat, _ vert: CGFloat) -> AnyView { _flxPadInsets(v, EdgeInsets(top: vert, leading: h, bottom: vert, trailing: h)) }
@inline(never) func _flxH(_ v: AnyView, _ h: CGFloat) -> AnyView { _flxFrame(v, nil, h, .center) }
@inline(never) func _flxW(_ v: AnyView, _ w: CGFloat) -> AnyView { _flxFrame(v, w, nil, .center) }
@inline(never) func _flxWH(_ v: AnyView, _ w: CGFloat, _ h: CGFloat) -> AnyView { _flxFrame(v, w, h, .center) }
@inline(never) func _flxMaxW(_ v: AnyView, _ maxW: CGFloat) -> AnyView { _flxFlexFrame(v, nil, maxW, nil, nil, .center) }
@inline(never) func _flxFillWLead(_ v: AnyView) -> AnyView { _flxFlexFrame(v, nil, .infinity, nil, nil, .leading) }
@inline(never) func _flxFill(_ v: AnyView) -> AnyView { _flxFlexFrame(v, nil, .infinity, nil, .infinity, .center) }
@inline(never) func _flxLineN(_ v: AnyView, _ limit: Int) -> AnyView { _flxLineLimit(v, limit, .tail) }
@inline(never) func _flxWrap(_ v: AnyView) -> AnyView { _flxFixed(v, false, true) }
@inline(never) func _flxNoWrap(_ v: AnyView) -> AnyView { _flxFixed(v, true, false) }

extension AnyView {
    @inline(__always) func flxPad(_ edges: Edge.Set = .all, _ length: CGFloat) -> AnyView { _flxPad(self, edges, length) }
    @inline(__always) func flxPad(_ length: CGFloat) -> AnyView { _flxPadAll(self, length) }
    @inline(__always) func flxPadH(_ length: CGFloat) -> AnyView { _flxPadH(self, length) }
    @inline(__always) func flxPad(_ h: CGFloat, _ v: CGFloat) -> AnyView { _flxPadHV(self, h, v) }
    @inline(__always) func flxPad(_ insets: EdgeInsets) -> AnyView { _flxPadInsets(self, insets) }
    @inline(__always) func flxFrame(height: CGFloat) -> AnyView { _flxH(self, height) }
    @inline(__always) func flxFrame(width: CGFloat) -> AnyView { _flxW(self, width) }
    @inline(__always) func flxFrame(width: CGFloat, height: CGFloat) -> AnyView { _flxWH(self, width, height) }
    @inline(__always) func flxFrame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFrame(self, width, height, alignment)
    }
    @inline(__always) func flxFlexFrame(maxWidth: CGFloat) -> AnyView { _flxMaxW(self, maxWidth) }
    @inline(__always) func flxFillWLead() -> AnyView { _flxFillWLead(self) }
    @inline(__always) func flxFill() -> AnyView { _flxFill(self) }
    @inline(__always) func flxFlexFrame(minWidth: CGFloat? = nil, maxWidth: CGFloat? = nil, minHeight: CGFloat? = nil, maxHeight: CGFloat? = nil, alignment: Alignment = .center) -> AnyView {
        _flxFlexFrame(self, minWidth, maxWidth, minHeight, maxHeight, alignment)
    }
    @inline(__always) func flxLineLimit(_ limit: Int) -> AnyView { _flxLineN(self, limit) }
    @inline(__always) func flxLineLimit(_ limit: Int? = 1, trunc: Text.TruncationMode = .tail) -> AnyView { _flxLineLimit(self, limit, trunc) }
    @inline(__always) func flxWrap() -> AnyView { _flxWrap(self) }
    @inline(__always) func flxNoWrap() -> AnyView { _flxNoWrap(self) }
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
    @MainActor @inline(__always) func flxPlainTask(_ op: @escaping @MainActor () async -> Void) -> AnyView { _flxPlainTask(self, op) }
    @inline(__always) func flxPlainStyle() -> AnyView { _flxPlainStyle(self) }
    @inline(__always) func flxTrack(_ tracking: CGFloat) -> AnyView { _flxTrack(self, tracking) }
    @inline(__always) func flxPlainTextField() -> AnyView { _flxPlainTextField(self) }
    @inline(__always) func flxBorderlessMenu(hiddenIndicator: Bool = false) -> AnyView { _flxBorderlessMenu(self, hiddenIndicator: hiddenIndicator) }
    @inline(__always) func flxOnAppear(_ perform: @escaping () -> Void) -> AnyView { _flxOnAppear(self, perform) }
    @MainActor @inline(__always) func flxOnAppearTask(_ op: @escaping @MainActor () async -> Void) -> AnyView { _flxOnAppearTask(self, op) }
    @inline(__always) func flxSetFont(_ font: Font) -> AnyView { _flxFont(self, font) }
    @inline(__always) func flxFg(_ color: Color) -> AnyView { _flxFg(self, color) }
    @inline(__always) func flxMonospacedDigit() -> AnyView { _flxMonoDigit(self) }
    @inline(__always) func flxA11yLabel(_ label: String) -> AnyView { _flxA11yLabel(self, label) }
    @inline(__always) func flxA11yToggle(_ label: String, isOn: Bool) -> AnyView { _flxA11yToggle(self, label, isOn) }
    @inline(__always) func flxSheet(_ isPresented: Binding<Bool>, onDismiss: (() -> Void)? = nil, _ content: @escaping () -> AnyView) -> AnyView {
        _flxSheet(self, isPresented: isPresented, onDismiss: onDismiss, content)
    }
    @inline(__always) func flxOverlay(alignment: Alignment = .center, _ overlay: AnyView) -> AnyView { _flxOverlay(self, alignment: alignment, overlay) }
    @inline(__always) func flxShadow(color: Color, radius: CGFloat, y: CGFloat) -> AnyView { _flxShadow(self, color: color, radius: radius, y: y) }
    @inline(__always) func flxTap(_ perform: @escaping () -> Void) -> AnyView { _flxTap(self, perform) }
    @inline(__always) func flxAny() -> AnyView { self }
}
