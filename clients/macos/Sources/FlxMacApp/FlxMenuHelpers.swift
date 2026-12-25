// SPDX-License-Identifier: Apache-2.0

import SwiftUI

/// Non-generic menu item model collapsing all `Menu`, `.contextMenu`, `Label`, and `ForEach`
/// SwiftUI generic specializations across `FlxMacApp` into a single shared implementation.
enum FlxMenuItem {
    case item(String, icon: String? = nil, destructive: Bool = false, disabled: Bool = false, action: () -> Void)
    case divider
    case sub(String, icon: String? = nil, [FlxMenuItem])
}

@ViewBuilder
private func _flxMenuLeaf(_ item: FlxMenuItem) -> some View {
    switch item {
    case .item(let title, let icon, let destructive, let disabled, let action):
        Button(role: destructive ? .destructive : nil, action: action) {
            if let icon { Label(title, systemImage: icon) } else { Text(title) }
        }.disabled(disabled)
    case .divider:
        Divider()
    case .sub:
        EmptyView()
    }
}

@ViewBuilder
private func _flxMenuList(_ items: [FlxMenuItem]) -> some View {
    ForEach(0..<items.count, id: \.self) { idx in
        let item = items[idx]
        switch item {
        case .sub(let title, let icon, let children):
            Menu {
                ForEach(0..<children.count, id: \.self) { cIdx in _flxMenuLeaf(children[cIdx]) }
            } label: {
                if let icon { Label(title, systemImage: icon) } else { Text(title) }
            }
        default:
            _flxMenuLeaf(item)
        }
    }
}

@MainActor @inline(never)
func flxMenu(
    _ items: [FlxMenuItem],
    label: AnyView,
    hiddenIndicator: Bool = true,
    fixed: Bool = false,
    accessibilityLabel: String? = nil
) -> AnyView {
    let menuOverlay = Menu {
        _flxMenuList(items)
    } label: {
        Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    .menuStyle(.borderlessButton)
    let ind = hiddenIndicator ? AnyView(menuOverlay.menuIndicator(.hidden)) : AnyView(menuOverlay)
    let combined = AnyView(
        label
            .overlay(ind.frame(maxWidth: .infinity, maxHeight: .infinity))
            .contentShape(Rectangle())
    ).flxCursor(.pointingHand)
    let sized = fixed ? _flxFixed(combined, true, true) : combined
    if let a = accessibilityLabel, !a.isEmpty {
        return _flxA11yLabel(sized, a)
    }
    return sized
}

@MainActor @inline(never)
func _flxContextMenu(_ v: AnyView, _ items: [FlxMenuItem]) -> AnyView {
    AnyView(v.contextMenu { _flxMenuList(items) })
}

@MainActor @inline(never)
func flxTextField(
    _ placeholder: String,
    text: Binding<String>,
    size: CGFloat = 12,
    weight: Font.Weight = .regular,
    design: Font.Design = .default,
    color: Color,
    onSubmit: (() -> Void)? = nil
) -> AnyView {
    let tf = TextField(placeholder, text: text)
        .textFieldStyle(.plain)
        .background(Color.clear)
        .focusEffectDisabled()
        .font(flxFont(size, weight, design))
        .foregroundColor(color)
    if let onSubmit {
        return AnyView(tf.onSubmit(onSubmit))
    }
    return AnyView(tf)
}

extension AnyView {
    @MainActor @inline(__always)
    func flxContextMenu(_ items: [FlxMenuItem]) -> AnyView {
        _flxContextMenu(self, items)
    }
}
