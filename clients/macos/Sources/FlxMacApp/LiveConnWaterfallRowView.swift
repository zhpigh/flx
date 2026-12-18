// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Single monochrome traffic waterfall row with proportional phase micro-bar (DNS / Connect / TLS / TTFB),
/// fail-closed privacy-bypass badge for sensitive domains, and 1-click replay action for non-bypassed entries.
struct LiveConnWaterfallRow: View {
    let entry: WaterfallEntry
    let scaleTotalMs: UInt64?
    let isReplaying: Bool
    let isOffline: Bool
    let viewModel: AppViewModel
    let localeStore: GlobalLocaleStore
    let palette: FlxCraftPalette

    @State private var isHovered: Bool = false

    var body: AnyView {
        let p = palette
        let statusColor: Color = {
            guard let code = entry.statusCode else { return p.textTertiary }
            if code >= 500 { return p.statusRed }
            if code >= 400 { return p.statusAmber }
            return p.textPrimary
        }()
        let durationColor: Color = entry.timings.resolvedTotalMs == nil ? p.textTertiary : p.textSecondary

        var topLine: [AnyView] = [
            CraftProtocolBadge(label: entry.method, palette: p),
            flxText(entry.displayHostPath, 12.5, .medium, p.textPrimary)
                .flxLineLimit(1, trunc: .middle)
                .flxHelp(entry.displayHostPath)
                .ltrTechnicalField(),
            flxNumericText(entry.formattedStatusCode, 11, .semibold, statusColor)
                .flxPad(.horizontal, 6).flxFrame(height: 19)
                .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
                .ltrTechnicalField(),
            flxSpacer(8),
            waterfallTimingBar(p),
            flxNumericText(entry.timings.formattedTotalText, 11.5, .medium, durationColor)
                .flxLineLimit(1)
                .flxFrame(width: 56, alignment: .trailing)
                .ltrTechnicalField()
        ]

        if entry.canReplay {
            topLine.append(
                _flxPlainBtn(
                    flxIcon(isReplaying ? "hourglass" : "arrow.clockwise", 10.5, .semibold, isHovered ? p.textPrimary : p.textSecondary)
                        .flxFrame(width: 24, height: 24)
                        .craftBoxSurface(
                            fill: isHovered ? p.rowSelectedFill : p.badgeFill,
                            border: p.badgeBorder,
                            radius: 6,
                            lineWidth: 0.5
                        )
                ) {
                    flxTask { _ = await viewModel.replayCapturedRequest(entry) }
                }
                .flxDisabled(isReplaying || isOffline)
                .flxHelp(localeStore.ui("waterfall.action_replay"))
                .flxA11yLabel(localeStore.ui("waterfall.action_replay"))
            )
        }

        var metaItems: [AnyView] = []
        if entry.privacyBypassed {
            metaItems.append(
                flxHList(spacing: 4, [
                    flxIcon("lock.shield", 9.5, .medium, p.textSecondary),
                    flxText(localeStore.ui("waterfall.privacy_bypassed"), 10.5, .medium, p.textSecondary)
                ])
                .flxPad(.horizontal, 6).flxFrame(height: 18)
                .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
                .flxHelp(localeStore.ui("waterfall.privacy_bypassed_hint"))
            )
        }
        if entry.isMocked {
            let suffix = entry.rewriteRuleName.map { " · \($0)" } ?? ""
            metaItems.append(neutralRulePill("\(localeStore.ui("waterfall.badge_mocked"))\(suffix)", p: p))
        } else if entry.isRewritten {
            let suffix = entry.rewriteRuleName.map { " · \($0)" } ?? ""
            metaItems.append(neutralRulePill("\(localeStore.ui("waterfall.badge_rewritten"))\(suffix)", p: p))
        }

        let phaseText = formattedPositivePhases(entry.timings)
        if !phaseText.isEmpty {
            metaItems.append(
                flxNumericText(phaseText, 10.5, .regular, p.textTertiary)
                    .flxLineLimit(1, trunc: .tail)
                    .ltrTechnicalField()
            )
        }
        metaItems.append(flxSpacer(4))
        if let bytes = entry.responseBytes, bytes > 0 {
            metaItems.append(
                flxNumericText(LiveConnFormatter.formatBytes(bytes), 10.5, .regular, p.textTertiary)
                    .ltrTechnicalField()
            )
        }
        if let ts = entry.startedAtMs, ts > 0 {
            metaItems.append(
                flxNumericText(LiveConnFormatter.formatClockTime(epochMs: ts), 10.5, .regular, p.textTertiary)
                    .ltrTechnicalField()
            )
        }

        var lines: [AnyView] = [flxHList(alignment: .center, spacing: 8, topLine)]
        if metaItems.count > 1 {
            lines.append(flxHList(alignment: .center, spacing: 6, metaItems))
        }

        return flxVList(alignment: .leading, spacing: 5, lines)
            .flxPad(flxEdge(6, 9))
            .craftBg(isHovered ? p.rowHoverFill : .clear, radius: 7)
            .flxHover { hovering in isHovered = hovering }
    }

    private func neutralRulePill(_ label: String, p: FlxCraftPalette) -> AnyView {
        flxText(label, 10.5, .medium, p.textSecondary)
            .flxLineLimit(1, trunc: .tail)
            .flxPad(.horizontal, 6).flxFrame(height: 18)
            .craftBoxSurface(fill: p.badgeFill, border: p.badgeBorder, radius: 5, lineWidth: 0.5)
    }

    /// Minimal monochrome proportional timing bar (DNS / Connect / TLS / TTFB).
    /// Strictly hides inapplicable/zero phases — never renders fake `0 ms` segments.
    private func waterfallTimingBar(_ p: FlxCraftPalette) -> AnyView {
        let trackWidth: CGFloat = 100
        let innerMax: CGFloat = trackWidth - 2
        let segments = entry.timings.visibleSegments(scaleTotalMs: scaleTotalMs)
        let helpText = formattedPositivePhases(entry.timings)

        var segViews: [AnyView] = []
        var usedWidth: CGFloat = 0
        for seg in segments {
            let remaining = max(0, innerMax - usedWidth)
            guard remaining >= 1 else { break }
            let rawW = max(2, CGFloat(seg.fraction) * innerMax)
            let clampedW = min(remaining, rawW)
            usedWidth += clampedW
            segViews.append(
                Rectangle()
                    .fill(segmentColor(seg.kind, palette: p))
                    .flxFrame(width: clampedW, height: 4)
            )
        }

        return flxZList(alignment: .leading, [
            AnyView(flxRR(3).fill(p.trackFill)).flxFrame(width: trackWidth, height: 6),
            flxHList(alignment: .center, spacing: 0, segViews)
                .flxClip()
                .flxPad(.horizontal, 1)
                .flxFrame(width: trackWidth, height: 6, alignment: .leading)
        ])
        .overlay { flxRR(3).strokeBorder(p.hairline, lineWidth: 0.5) }
        .flxHelp(helpText.isEmpty ? "—" : helpText)
        .ltrTechnicalField()
    }

    private func segmentColor(_ kind: WaterfallTimingPhases.PhaseKind, palette p: FlxCraftPalette) -> Color {
        switch kind {
        case .dns:
            return p.isDark ? Color(hex: 0x5E5E5E) : Color(hex: 0xB5B5B5)
        case .connect:
            return p.isDark ? Color(hex: 0x858585) : Color(hex: 0x828282)
        case .tls:
            return p.isDark ? Color(hex: 0xB5B5B5) : Color(hex: 0x4A4A4A)
        case .ttfb:
            return p.isDark ? Color(hex: 0xEFEFEF) : Color(hex: 0x141414)
        }
    }

    private func formattedPositivePhases(_ timings: WaterfallTimingPhases) -> String {
        var parts: [String] = []
        if let dns = timings.dnsMs, dns > 0 {
            parts.append("\(localeStore.ui("waterfall.phase_dns")) \(dns) ms")
        }
        if let conn = timings.connectMs, conn > 0 {
            parts.append("\(localeStore.ui("waterfall.phase_connect")) \(conn) ms")
        }
        if let tls = timings.tlsMs, tls > 0 {
            parts.append("\(localeStore.ui("waterfall.phase_tls")) \(tls) ms")
        }
        if let ttfb = timings.ttfbMs, ttfb > 0 {
            parts.append("\(localeStore.ui("waterfall.phase_ttfb")) \(ttfb) ms")
        }
        return parts.joined(separator: " · ")
    }
}
