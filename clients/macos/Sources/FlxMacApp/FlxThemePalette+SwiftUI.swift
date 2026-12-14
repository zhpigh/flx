// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

extension SolidTheme {
    var nsAppearanceName: NSAppearance.Name {
        colorScheme == .light ? .aqua : .darkAqua
    }

    var nsAppearance: NSAppearance? {
        NSAppearance(named: nsAppearanceName)
    }
}

extension ThemePreference {
    /// SwiftUI `.preferredColorScheme(_:)` target; `nil` preserves live macOS appearance for `.system`.
    var preferredColorScheme: ColorScheme? {
        switch self {
        case .system: return nil
        case .light: return .light
        case .dark: return .dark
        }
    }

    /// AppKit `NSWindow.appearance` / `NSApp.appearance` target (`nil` follows macOS System Appearance).
    var windowAppearance: NSAppearance? {
        switch self {
        case .system: return nil
        case .light: return SolidTheme.light.nsAppearance
        case .dark: return SolidTheme.dark.nsAppearance
        }
    }
}

extension View {
    /// Forces strict Left-to-Right isolation for network/numeric strings in RTL locales.
    func ltrTechnicalField() -> some View {
        self.environment(\.layoutDirection, .leftToRight)
    }
}

/// Native macOS semantic color for connection status indicator dots.
func nativeConnectionDotColor(phase: DaemonConnectionPhase, isSysProxyEnabled: Bool) -> Color {
    switch phase {
    case .connected:
        return isSysProxyEnabled ? .green : Color(nsColor: .tertiaryLabelColor)
    case .connecting, .reconnecting:
        return .orange
    case .offline:
        return .red
    }
}

/// Native macOS semantic color mapping for node latency readouts:
/// `< 100 ms` green, `100...300 ms` orange, `> 300 ms` / timeout red, untested secondary.
func nativeLatencyColor(for display: NodeLatencyDisplay) -> Color {
    switch display {
    case .measured(let ms):
        if ms < 100 {
            return .green
        } else if ms <= 300 {
            return .orange
        } else {
            return .red
        }
    case .timeout:
        return .red
    case .untested:
        return .secondary
    }
}

func latencyText(for display: NodeLatencyDisplay, localeStore: GlobalLocaleStore) -> String {
    switch display {
    case .measured(let ms):
        return "\(ms) ms"
    case .timeout:
        return localeStore.ui("nodes.timeout")
    case .untested:
        return "—"
    }
}
