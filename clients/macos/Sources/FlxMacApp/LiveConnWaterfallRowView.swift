// SPDX-License-Identifier: Apache-2.0
#if !FLX_LEAN_RELEASE

import FlxClientCore
import SwiftUI

/// Single monochrome traffic waterfall row with proportional phase micro-bar (DNS / Connect / TLS / TTFB),
/// fail-closed privacy-bypass badge for sensitive domains, and 1-click replay action for non-bypassed entries.
@MainActor @inline(never)
func LiveConnWaterfallRow(
    entry: WaterfallEntry,
    scaleTotalMs: UInt64?,
    isReplaying: Bool,
    isOffline: Bool,
    viewModel: AppViewModel,
    localeStore: GlobalLocaleStore,
    palette: FlxCraftPalette
) -> AnyView {
    let p = palette
    let statusColor: Color = {
        guard let code = entry.statusCode else { return p.textTertiary }
        if code >= 500 { return p.statusRed }
        if code >= 400 { return p.statusAmber }
        return p.textPrimary
    }()
    let durationColor: Color = entry.timings.resolvedTotalMs == nil ? p.textTertiary : p.textSecondary
    let timingBar = _waterfallTimingBar(entry: entry, scaleTotalMs: scaleTotalMs, localeStore: localeStore, p: p)
    let phaseText = _waterfallPositivePhases(entry.timings, localeStore: localeStore)

    var metaItems: [AnyView] = []
    if entry.privacyBypassed {
        metaItems.append(
            flxH2(4, p.ic("lock.shield", _fs(19, 1, 22)), p.u(localeStore, _Uk.waterfall_privacy_bypassed, _fs(21, 1, 22)))
            .flxPadH(6).flxFrame(height: 18)
            .flxBox(p, 17, 18, 5)
            .flxHelp(localeStore.ui(_Uk.waterfall_privacy_bypassed_hint))
        )
    }
    if entry.isMocked {
        let suffix = entry.rewriteRuleName.map { " · \($0)" } ?? ""
        metaItems.append(_waterfallRulePill("\(localeStore.ui(_Uk.waterfall_badge_mocked))\(suffix)", p: p))
    } else if entry.isRewritten {
        let suffix = entry.rewriteRuleName.map { " · \($0)" } ?? ""
        metaItems.append(_waterfallRulePill("\(localeStore.ui(_Uk.waterfall_badge_rewritten))\(suffix)", p: p))
    }
    if !phaseText.isEmpty {
        metaItems.append(p.n(phaseText, _fs(21, 0, 23)).flxLineLimit(1, trunc: .tail).ltrTechnicalField())
    }
    metaItems.append(flxSpacer(4))
    if let bytes = entry.responseBytes, bytes > 0 {
        metaItems.append(p.n(LiveConnFormatter.formatBytes(bytes), _fs(21, 0, 23)).ltrTechnicalField())
    }
    if let ts = entry.startedAtMs, ts > 0 {
        metaItems.append(p.n(LiveConnFormatter.formatClockTime(epochMs: ts), _fs(21, 0, 23)).ltrTechnicalField())
    }
    let metaLine: AnyView? = metaItems.count > 1 ? flxHL(6, metaItems) : nil

    return _flxHoverState { isHovered in
        var topLine: [AnyView] = [
            CraftProtocolBadge(label: entry.method, palette: p),
            p.t(entry.displayHostPath, _fs(25, 1, 21))
                .flxLineLimit(1, trunc: .middle)
                .flxHelp(entry.displayHostPath)
                .ltrTechnicalField(),
            flxNumericText(entry.formattedStatusCode, 11, .semibold, statusColor)
                .flxPadH(6).flxFrame(height: 19)
                .flxBox(p, 17, 18, 5)
                .ltrTechnicalField(),
            flxSpacer(8),
            timingBar,
            flxNumericText(entry.timings.formattedTotalText, 11.5, .medium, durationColor)
                .flxLineLimit(1)
                .flxFrame(width: 56, alignment: .trailing)
                .ltrTechnicalField()
        ]
        if entry.canReplay {
            topLine.append(
                _flxPlainTask(
                    flxIcon(isReplaying ? "hourglass" : "arrow.clockwise", 10.5, .semibold, isHovered ? p.textPrimary : p.textSecondary)
                        .flxFrame(width: 24, height: 24)
                        .craftBoxSurface(
                            fill: isHovered ? p.rowSelectedFill : p.badgeFill,
                            border: p.badgeBorder,
                            radius: 6,
                            lineWidth: 0.5
                        )
                ) { _ = await viewModel.replayCapturedRequest(entry) }
                .flxDisabled(isReplaying || isOffline)
                .flxHelp(localeStore.ui(_Uk.waterfall_action_replay))
                .flxA11yLabel(localeStore.ui(_Uk.waterfall_action_replay))
            )
        }
        var lines: [AnyView] = [flxHL(8, topLine)]
        if let metaLine { lines.append(metaLine) }
        return flxVL(5, lines)
            .flxPad(6, 9)
            .craftBg(isHovered ? p.rowHoverFill : .clear, radius: 7)
    }
}

private func _waterfallRulePill(_ label: String, p: FlxCraftPalette) -> AnyView {
    p.t(label, _fs(21, 1, 22))
        .flxLineLimit(1, trunc: .tail)
        .flxPadH(6).flxFrame(height: 18)
        .flxBox(p, 17, 18, 5)
}

@MainActor @inline(never)
private func _waterfallTimingBar(entry: WaterfallEntry, scaleTotalMs: UInt64?, localeStore: GlobalLocaleStore, p: FlxCraftPalette) -> AnyView {
    let trackWidth: CGFloat = 100
    let innerMax: CGFloat = trackWidth - 2
    let segments = entry.timings.visibleSegments(scaleTotalMs: scaleTotalMs)
    let helpText = _waterfallPositivePhases(entry.timings, localeStore: localeStore)

    var segViews: [AnyView] = []
    var usedWidth: CGFloat = 0
    for seg in segments {
        let remaining = max(0, innerMax - usedWidth)
        guard remaining >= 1 else { break }
        let clampedW = min(remaining, max(2, CGFloat(seg.fraction) * innerMax))
        usedWidth += clampedW
        let col: Color
        switch seg.kind {
        case .dns: col = p.isDark ? Color(hex: 0x5E5E5E) : Color(hex: 0xB5B5B5)
        case .connect: col = p.isDark ? Color(hex: 0x858585) : Color(hex: 0x828282)
        case .tls: col = p.isDark ? Color(hex: 0xB5B5B5) : Color(hex: 0x4A4A4A)
        case .ttfb: col = p.isDark ? Color(hex: 0xEFEFEF) : Color(hex: 0x141414)
        }
        segViews.append(Rectangle().fill(col).flxFrame(width: clampedW, height: 4))
    }

    return flxZList(alignment: .leading, [
        AnyView(flxRR(3).fill(p.trackFill)).flxFrame(width: trackWidth, height: 6),
        flxHL(0, segViews).flxClip().flxPadH(1).flxFrame(width: trackWidth, height: 6, alignment: .leading)
    ])
    .overlay { flxRR(3).strokeBorder(p.hairline, lineWidth: 0.5) }
    .flxHelp(helpText.isEmpty ? "—" : helpText)
    .ltrTechnicalField()
}

@MainActor
private func _waterfallPositivePhases(_ timings: WaterfallTimingPhases, localeStore: GlobalLocaleStore) -> String {
    var parts: [String] = []
    if let dns = timings.dnsMs, dns > 0 { parts.append("\(localeStore.ui(_Uk.waterfall_phase_dns)) \(dns) ms") }
    if let conn = timings.connectMs, conn > 0 { parts.append("\(localeStore.ui(_Uk.waterfall_phase_connect)) \(conn) ms") }
    if let tls = timings.tlsMs, tls > 0 { parts.append("\(localeStore.ui(_Uk.waterfall_phase_tls)) \(tls) ms") }
    if let ttfb = timings.ttfbMs, ttfb > 0 { parts.append("\(localeStore.ui(_Uk.waterfall_phase_ttfb)) \(ttfb) ms") }
    return parts.joined(separator: " · ")
}
#endif
