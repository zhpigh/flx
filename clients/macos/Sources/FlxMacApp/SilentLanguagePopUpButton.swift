// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

/// Custom `NSPopUpButtonCell` that enables AXValue selection for background accessibility
/// automation while preserving 100% native `NSMenu` click selection.
private final class SilentPopUpButtonCell: NSPopUpButtonCell {
    override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {
        if selector == #selector(NSAccessibilityProtocol.setAccessibilityValue(_:)) { return true }
        return super.isAccessibilitySelectorAllowed(selector)
    }

    override func setAccessibilityValue(_ value: Any?) {
        if let btn = controlView as? SilentPopUpButton {
            btn.setAccessibilityValue(value)
            return
        }
        super.setAccessibilityValue(value)
    }
}

/// SwiftUI bridge around `SilentPopUpButton` that preserves an open `NSMenu` across
/// hover changes and 1-second daemon polling ticks so selecting ANY language works reliably.
struct SilentLanguagePopUpButton: NSViewRepresentable {
    let options: [SovereignLanguageOption]
    let selectedCode: String
    let accessibilityTitle: String
    let onHover: (Bool) -> Void
    let onSelect: (String) -> Void

    final class Coordinator: NSObject, NSMenuDelegate {
        var onSelect: (String) -> Void
        var lastOptions: [SovereignLanguageOption] = []
        var isMenuOpen: Bool = false
        weak var button: SilentPopUpButton?

        init(onSelect: @escaping (String) -> Void) { self.onSelect = onSelect }

        func menuWillOpen(_ menu: NSMenu) { isMenuOpen = true }
        func menuDidClose(_ menu: NSMenu) { isMenuOpen = false }

        @objc func menuItemPicked(_ sender: NSMenuItem) {
            if let btn = button {
                btn.select(sender)
            }
            if let code = sender.representedObject as? String { onSelect(code) }
        }

        @objc func selectionChanged(_ sender: NSPopUpButton) {
            if let code = sender.selectedItem?.representedObject as? String { onSelect(code) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator(onSelect: onSelect) }

    func makeNSView(context: Context) -> SilentPopUpButton {
        let btn = SilentPopUpButton(frame: .zero, pullsDown: false)
        btn.cell = SilentPopUpButtonCell(textCell: "", pullsDown: false)
        btn.isBordered = false
        btn.target = context.coordinator
        btn.action = #selector(Coordinator.selectionChanged(_:))
        btn.onHoverChange = onHover
        btn.onAccessibilitySelect = onSelect
        context.coordinator.button = btn
        btn.updateTrackingAreas()
        syncMenu(btn, coordinator: context.coordinator)
        return btn
    }

    func updateNSView(_ btn: SilentPopUpButton, context: Context) {
        context.coordinator.onSelect = onSelect
        context.coordinator.button = btn
        btn.onHoverChange = onHover
        btn.onAccessibilitySelect = onSelect
        syncMenu(btn, coordinator: context.coordinator)
    }

    private func syncMenu(_ btn: SilentPopUpButton, coordinator: Coordinator) {
        btn.customAccessibilityLabel = accessibilityTitle
        btn.setAccessibilityTitle(accessibilityTitle)
        guard !coordinator.isMenuOpen else { return }
        if coordinator.lastOptions != options || btn.menu == nil {
            coordinator.lastOptions = options
            let menu = NSMenu()
            menu.delegate = coordinator
            for (idx, opt) in options.enumerated() {
                let item = NSMenuItem(title: opt.label, action: #selector(Coordinator.menuItemPicked(_:)), keyEquivalent: "")
                item.target = coordinator
                item.representedObject = opt.code
                menu.addItem(item)
                if idx == 0 && options.count > 1 { menu.addItem(.separator()) }
            }
            btn.menu = menu
        }
        if let match = btn.menu?.items.first(where: { ($0.representedObject as? String) == selectedCode }) {
            if btn.selectedItem !== match { btn.select(match) }
        }
    }
}
