// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxWatchCore
#if canImport(SwiftUI)
import SwiftUI

/// Minimalist Watch Dial Complication view rendering tunnel status, active mode (`RULE`/`GLOBAL`),
/// active exit ISO code, and pending Mesh pairing approval indicator (zero emoji).
public struct FlxWatchDialComplicationView: View {
    public let snapshot: FlxWatchDialSnapshot

    public init(snapshot: FlxWatchDialSnapshot) {
        self.snapshot = snapshot
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                FlxWatchBrandMark(size: 13)
                Circle()
                    .fill(snapshot.connected ? Color.green : Color.gray)
                    .frame(width: 6, height: 6)
                Text("flx")
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                Spacer()
                if snapshot.pendingApprovals > 0 {
                    Text("\(snapshot.pendingApprovals)")
                        .font(.system(size: 10, weight: .bold, design: .monospaced))
                        .foregroundColor(.orange)
                }
            }
            Text(snapshot.connected ? "\(snapshot.exitIso) · \(snapshot.mode.rawValue.uppercased())" : "OFF")
                .font(.system(size: 12, weight: .semibold, design: .monospaced))
            if let rtt = snapshot.rttMs {
                Text("\(rtt) ms")
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundColor(.secondary)
            }
        }
        .padding(6)
    }
}
#endif
