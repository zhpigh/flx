// SPDX-License-Identifier: Apache-2.0

import AppKit
import FlxClientCore
import SwiftUI

extension FlxRGBA {
    var swiftUIColor: Color {
        Color(.sRGB, red: r, green: g, blue: b, opacity: a)
    }

    var nsColor: NSColor {
        NSColor(srgbRed: CGFloat(r), green: CGFloat(g), blue: CGFloat(b), alpha: CGFloat(a))
    }
}

extension View {
    /// Forces strict Left-to-Right isolation for technical fields (IPs, ports, URLs, CIDRs, ISO codes)
    /// so RTL locales (`ar`, `he`, `fa`, `ur`) never reverse network identifiers.
    func ltrTechnicalField() -> some View {
        self.environment(\.layoutDirection, .leftToRight)
    }
}
