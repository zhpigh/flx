// SPDX-License-Identifier: Apache-2.0

import SwiftUI

private struct FlxStaticSnapshotKey: EnvironmentKey {
    static let defaultValue: Bool = false
}

extension EnvironmentValues {
    /// True only during headless `ImageRenderer` 2x Retina export, where AppKit-backed
    /// `ScrollView` / `TextEditor` / `TextField` controls are rendered as pure SwiftUI equivalents.
    var flxIsStaticSnapshot: Bool {
        get { self[FlxStaticSnapshotKey.self] }
        set { self[FlxStaticSnapshotKey.self] = newValue }
    }
}
