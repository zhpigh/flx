// SPDX-License-Identifier: Apache-2.0

import CoreGraphics
import Foundation

/// Pure-logic sidebar width clamping, collapse threshold, double-click reset, and persistence
/// matching `.sb-resizer` (`startSidebarResize` / `resetSidebarWidth`) in `flx-design.html`.
public enum FlxSidebarLayoutStore {
    public static let defaultMainWidth: CGFloat = 156
    public static let defaultSettingsWidth: CGFloat = 156
    public static let defaultRtlSettingsWidth: CGFloat = 212
    public static let minExpandedWidth: CGFloat = 136
    public static let maxExpandedWidth: CGFloat = 260
    public static let collapseThreshold: CGFloat = 100
    public static let collapsedWidth: CGFloat = 72

    public static let mainWidthKey = "flx.ui.mainSidebarWidth"
    public static let mainCollapsedKey = "flx.ui.mainSidebarCollapsed"
    public static let settingsWidthKey = "flx.ui.settingsSidebarWidth"

    public static func clampExpandedWidth(_ width: CGFloat) -> CGFloat {
        min(maxExpandedWidth, max(minExpandedWidth, width.rounded()))
    }

    public static func computeDrag(
        startWidth: CGFloat,
        deltaX: CGFloat,
        isRTL: Bool,
        allowCollapse: Bool,
        fallbackExpandedWidth: CGFloat
    ) -> (width: CGFloat, collapsed: Bool) {
        let raw = startWidth + (isRTL ? -deltaX : deltaX)
        if allowCollapse && raw < collapseThreshold {
            return (clampExpandedWidth(fallbackExpandedWidth), true)
        }
        return (clampExpandedWidth(raw), false)
    }

    public static func loadMainWidth(defaults: UserDefaults = .standard) -> CGFloat {
        guard defaults.object(forKey: mainWidthKey) != nil else { return defaultMainWidth }
        let stored = CGFloat(defaults.double(forKey: mainWidthKey))
        return stored > 0 ? clampExpandedWidth(stored) : defaultMainWidth
    }

    public static func saveMainWidth(_ width: CGFloat, defaults: UserDefaults = .standard) {
        defaults.set(Double(clampExpandedWidth(width)), forKey: mainWidthKey)
    }

    public static func loadMainCollapsed(defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: mainCollapsedKey)
    }

    public static func saveMainCollapsed(_ collapsed: Bool, defaults: UserDefaults = .standard) {
        defaults.set(collapsed, forKey: mainCollapsedKey)
    }

    public static func resetMain(defaults: UserDefaults = .standard) -> (width: CGFloat, collapsed: Bool) {
        saveMainWidth(defaultMainWidth, defaults: defaults)
        saveMainCollapsed(false, defaults: defaults)
        return (defaultMainWidth, false)
    }

    public static func loadSettingsWidth(isRTL: Bool, defaults: UserDefaults = .standard) -> CGFloat {
        let fallback = isRTL ? defaultRtlSettingsWidth : defaultSettingsWidth
        guard defaults.object(forKey: settingsWidthKey) != nil else { return fallback }
        let stored = CGFloat(defaults.double(forKey: settingsWidthKey))
        return stored > 0 ? clampExpandedWidth(stored) : fallback
    }

    public static func saveSettingsWidth(_ width: CGFloat, defaults: UserDefaults = .standard) {
        defaults.set(Double(clampExpandedWidth(width)), forKey: settingsWidthKey)
    }

    public static func resetSettings(isRTL: Bool, defaults: UserDefaults = .standard) -> CGFloat {
        let target = isRTL ? defaultRtlSettingsWidth : defaultSettingsWidth
        defaults.removeObject(forKey: settingsWidthKey)
        return target
    }
}

/// Pure-logic interactive Topology viewport transform (zoom `50%...200%`, canvas pan, and per-node drag offsets)
/// matching `startTopoPan`, `startTopoDrag`, `onTopoWheel`, and `resetTopoView` in `flx-design.html`.
public struct FlxTopologyTransform: Equatable, Sendable {
    public static let minZoomPct: Int = 50
    public static let maxZoomPct: Int = 200
    public static let defaultZoomPct: Int = 100

    public var zoomPct: Int = defaultZoomPct
    public var panOffset: CGSize = .zero
    public var nodeOffsets: [String: CGSize] = [:]

    public init(
        zoomPct: Int = defaultZoomPct,
        panOffset: CGSize = .zero,
        nodeOffsets: [String: CGSize] = [:]
    ) {
        self.zoomPct = Self.clampZoom(zoomPct)
        self.panOffset = panOffset
        self.nodeOffsets = nodeOffsets
    }

    public var scale: CGFloat { CGFloat(zoomPct) / 100.0 }

    public var isDefault: Bool {
        zoomPct == Self.defaultZoomPct && panOffset == .zero && nodeOffsets.isEmpty
    }

    public static func clampZoom(_ pct: Int) -> Int {
        min(maxZoomPct, max(minZoomPct, pct))
    }

    public mutating func zoomBy(_ deltaPct: Int) {
        zoomPct = Self.clampZoom(zoomPct + deltaPct)
    }

    public mutating func zoomByWheelDelta(_ deltaY: CGFloat) {
        let factor = CGFloat(exp(Double(-deltaY) * 0.004))
        let next = Int((CGFloat(zoomPct) * factor).rounded())
        zoomPct = Self.clampZoom(next == zoomPct && deltaY != 0 ? (deltaY < 0 ? zoomPct + 1 : zoomPct - 1) : next)
    }

    public mutating func zoomByMagnification(_ delta: CGFloat) {
        let factor = max(0.5, 1.0 + delta)
        zoomPct = Self.clampZoom(Int((CGFloat(zoomPct) * factor).rounded()))
    }

    public mutating func panBy(_ delta: CGSize) {
        panOffset = CGSize(width: panOffset.width + delta.width, height: panOffset.height + delta.height)
    }

    public mutating func setPan(start: CGSize, delta: CGSize) {
        panOffset = CGSize(width: start.width + delta.width, height: start.height + delta.height)
    }

    public func offset(for key: String) -> CGSize {
        nodeOffsets[key] ?? .zero
    }

    public mutating func setNodeOffset(key: String, start: CGSize, screenDelta: CGSize) {
        let z = max(0.5, scale)
        nodeOffsets[key] = CGSize(
            width: start.width + screenDelta.width / z,
            height: start.height + screenDelta.height / z
        )
    }

    public mutating func reset() {
        zoomPct = Self.defaultZoomPct
        panOffset = .zero
        nodeOffsets.removeAll()
    }
}
