// SPDX-License-Identifier: Apache-2.0

import Foundation

/// Semantic latency tier used across Home Hero, Node rows, Auto Select, and Menu Bar.
/// Guarantees zero fake green `0 ms`: nil / zero values strictly classify as `.untested` (neutral gray).
public enum LatencySemanticTier: Equatable, Sendable {
    case fast
    case moderate
    case slow
    case timeout
    case untested
}

/// Single source of truth for zero-fake-`0 ms` latency normalization and text formatting.
public enum NodeLatencyGuard {
    /// Normalize an optional RTT reading & timeout flag into `NodeLatencyDisplay`.
    /// Explicit timeout always wins over stale cached RTT; `nil` and `0` strictly map to `.untested`.
    public static func normalize(rttMs: UInt64?, isTimedOut: Bool = false) -> NodeLatencyDisplay {
        if isTimedOut { return .timeout }
        if let ms = rttMs, ms > 0 { return .measured(ms) }
        return .untested
    }

    /// Format `NodeLatencyDisplay` for human presentation.
    /// Never renders `"0 ms"`: `.measured(0)` and `.untested` both return `"—"`.
    public static func formatText(for display: NodeLatencyDisplay, timeoutLabel: String) -> String {
        switch display {
        case .measured(let ms):
            return ms > 0 ? "\(ms) ms" : "—"
        case .timeout:
            return timeoutLabel
        case .untested:
            return "—"
        }
    }

    /// Resolve semantic color tier for `NodeLatencyDisplay`.
    /// Never classifies `0 ms` or `.untested` as `.fast` (green).
    public static func semanticTier(for display: NodeLatencyDisplay) -> LatencySemanticTier {
        switch display {
        case .measured(let ms):
            guard ms > 0 else { return .untested }
            if ms < 80 { return .fast }
            if ms < 220 { return .moderate }
            return .slow
        case .timeout:
            return .timeout
        case .untested:
            return .untested
        }
    }

    /// Format an optional positive RTT suffix (e.g. `"28 ms"`), returning `nil` for `nil` or `0`.
    public static func formatOptionalPositiveRtt(_ rttMs: UInt64?) -> String? {
        guard let ms = rttMs, ms > 0 else { return nil }
        return "\(ms) ms"
    }
}
