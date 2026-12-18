// SPDX-License-Identifier: Apache-2.0

import Foundation

public extension TrafficFormatter {
    /// Returns `true` only when the proxy is active and at least one real sample has non-zero throughput.
    /// Used to suppress obtrusive horizontal baseline/flatline strokes beneath idle `0 B/s` readouts.
    static func hasLiveSparklineSignal(
        samples: [Double],
        isActive: Bool
    ) -> Bool {
        guard isActive else { return false }
        return (samples.max() ?? 0) > 0
    }

    /// Computes honest normalized Y points in `[0.06, 0.92]` strictly from real throughput samples.
    /// Never fabricates synthetic curves when real samples are missing or all zero.
    static func normalizedSparklinePoints(
        samples: [Double],
        isActive: Bool,
        minPoints: Int = 8
    ) -> [Double] {
        let count = max(2, minPoints)
        guard isActive, !samples.isEmpty else {
            return Array(repeating: 0.06, count: count)
        }
        let sanitized = samples.map { max(0.0, $0) }
        guard let maxVal = sanitized.max(), maxVal > 0 else {
            return Array(repeating: 0.06, count: count)
        }
        let padded: [Double]
        if sanitized.count < count {
            padded = Array(repeating: 0.0, count: count - sanitized.count) + sanitized
        } else {
            padded = sanitized
        }
        return padded.map { v in
            v <= 0 ? 0.06 : min(0.92, max(0.08, v / maxVal))
        }
    }
}

/// Placement mode for the optional right node inspector drawer.
public enum ConnectInspectorPlacement: Equatable, Sendable {
    case hidden
    case inline
    case overlay
}

/// Deterministic responsive layout solver guaranteeing zero horizontal overflow
/// across `920 pt` default and `780 pt` minimum macOS windows in both CJK and English locales.
public struct ConnectLayoutMetrics: Equatable, Sendable {
    public let effectiveMiddleWidth: Double
    public let maxMiddleWidth: Double
    public let stageWidth: Double
    public let inspectorPlacement: ConnectInspectorPlacement
    public let inspectorWidth: Double
    public let useCompactTwoRowActions: Bool

    public static func solve(
        detailWidth: Double,
        requestedMiddleWidth: Double,
        inspectorRequested: Bool,
        minMiddle: Double = 220,
        maxMiddle: Double = 340,
        minStage: Double = 360,
        dividerWidth: Double = 0.5,
        inlineInspectorWidth: Double = 224
    ) -> ConnectLayoutMetrics {
        let placement: ConnectInspectorPlacement
        let reservedInlineInspector: Double
        if !inspectorRequested {
            placement = .hidden
            reservedInlineInspector = 0
        } else if detailWidth >= minMiddle + dividerWidth + minStage + inlineInspectorWidth + 1 {
            placement = .inline
            reservedInlineInspector = inlineInspectorWidth + 0.5
        } else {
            placement = .overlay
            reservedInlineInspector = 0
        }

        let allowedMaxMiddle = min(
            maxMiddle,
            max(minMiddle, detailWidth - dividerWidth - minStage - reservedInlineInspector)
        )
        let clampedMiddle = min(allowedMaxMiddle, max(minMiddle, requestedMiddleWidth))
        let stage = max(0, detailWidth - clampedMiddle - dividerWidth - reservedInlineInspector)
        let useTwoRows = stage < 460
        return ConnectLayoutMetrics(
            effectiveMiddleWidth: clampedMiddle,
            maxMiddleWidth: allowedMaxMiddle,
            stageWidth: stage,
            inspectorPlacement: placement,
            inspectorWidth: placement == .overlay ? 232 : inlineInspectorWidth,
            useCompactTwoRowActions: useTwoRows
        )
    }
}
