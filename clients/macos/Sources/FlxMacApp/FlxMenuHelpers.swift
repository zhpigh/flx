// SPDX-License-Identifier: Apache-2.0

import SwiftUI

/// Non-generic menu item model collapsing all `Menu`, `.contextMenu`, `Label`, and `ForEach`
/// SwiftUI generic specializations across `FlxMacApp` into a single shared implementation.
enum FlxMenuItem {
    case item(String, icon: String? = nil, destructive: Bool = false, disabled: Bool = false, action: () -> Void)
    case divider
    case sub(String, icon: String? = nil, [FlxMenuItem])
}

private struct FlxMenuLeafView: View {
    let item: FlxMenuItem

    var body: some View {
        switch item {
        case .item(let title, let icon, let destructive, let disabled, let action):
            Button(role: destructive ? .destructive : nil, action: action) {
                if let icon {
                    Label(title, systemImage: icon)
                } else {
                    Text(title)
                }
            }
            .disabled(disabled)
        case .divider:
            Divider()
        case .sub:
            EmptyView()
        }
    }
}

private struct FlxMenuListView: View {
    let items: [FlxMenuItem]

    var body: some View {
        ForEach(0..<items.count, id: \.self) { idx in
            let item = items[idx]
            switch item {
            case .sub(let title, let icon, let children):
                Menu {
                    ForEach(0..<children.count, id: \.self) { cIdx in
                        FlxMenuLeafView(item: children[cIdx])
                    }
                } label: {
                    if let icon {
                        Label(title, systemImage: icon)
                    } else {
                        Text(title)
                    }
                }
            default:
                FlxMenuLeafView(item: item)
            }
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
    let base = Menu {
        FlxMenuListView(items: items)
    } label: {
        label
    }
    .menuStyle(.borderlessButton)
    let ind = hiddenIndicator ? AnyView(base.menuIndicator(.hidden)) : AnyView(base)
    let sized = fixed ? _flxFixed(ind, true, true) : ind
    if let a = accessibilityLabel, !a.isEmpty {
        return _flxA11yLabel(sized, a)
    }
    return sized
}

@MainActor @inline(never)
func _flxContextMenu(_ v: AnyView, _ items: [FlxMenuItem]) -> AnyView {
    AnyView(v.contextMenu { FlxMenuListView(items: items) })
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
