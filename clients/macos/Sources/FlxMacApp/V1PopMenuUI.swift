// SPDX-License-Identifier: Apache-2.0

import FlxClientCore
import SwiftUI

/// Sleek monochrome `.pop-menu` entry matching `flx-design.html` (section headers, 2-line rich items,
/// right-aligned counts & checkmarks, hairline dividers, and destructive actions).
enum V1PopEntry {
    case section(String, trailingIcon: FlxActionIconKind? = nil, trailingHelp: String = "", trailingAction: (() -> Void)? = nil)
    case item(
        title: String,
        subtitle: String? = nil,
        count: String? = nil,
        selected: Bool = false,
        showCheck: Bool = false,
        destructive: Bool = false,
        disabled: Bool = false,
        action: () -> Void
    )
    case divider
}

/// Reusable monochrome `.pop-menu` button anchored via native `.popover` (never clipped by ScrollViews,
/// auto-dismisses on outside click or Esc, zero bulky native NSMenu chrome).
@MainActor @inline(never)
func v1PopMenuButton(
    entries: [V1PopEntry],
    palette: FlxCraftPalette,
    minWidth: CGFloat = 136,
    maxWidth: CGFloat = 260,
    accessibilityLabel: String = "",
    help: String = "",
    label: @escaping (_ isOpen: Bool) -> AnyView
) -> AnyView {
    AnyView(_V1PopMenuHostView(
        entries: entries,
        palette: palette,
        minWidth: minWidth,
        maxWidth: maxWidth,
        accessibilityLabel: accessibilityLabel,
        help: help,
        label: label
    ))
}

/// Custom-content monochrome popover button (used for multi-section filter popups with inline dimension switchers).
@MainActor @inline(never)
func v1CustomPopButton(
    palette: FlxCraftPalette,
    accessibilityLabel: String = "",
    help: String = "",
    label: @escaping (_ isOpen: Bool) -> AnyView,
    content: @escaping (_ dismiss: @escaping () -> Void) -> AnyView
) -> AnyView {
    AnyView(_V1CustomPopHostView(
        palette: palette,
        accessibilityLabel: accessibilityLabel,
        help: help,
        label: label,
        content: content
    ))
}

private struct _V1PopMenuHostView: View {
    let entries: [V1PopEntry]
    let palette: FlxCraftPalette
    let minWidth: CGFloat
    let maxWidth: CGFloat
    let accessibilityLabel: String
    let help: String
    let label: (_ isOpen: Bool) -> AnyView

    @State private var isPresented: Bool = false
    @State private var hoveredIdx: Int = -1

    var body: some View {
        Button {
            isPresented.toggle()
        } label: {
            label(isPresented)
        }
        .buttonStyle(.plain)
        .flxCursor(.pointingHand)
        .accessibilityLabel(accessibilityLabel)
        .help(help.isEmpty ? Text("") : Text(verbatim: help))
        .popover(isPresented: $isPresented, attachmentAnchor: .rect(.bounds), arrowEdge: .bottom) {
            VStack(alignment: .leading, spacing: 1) {
                ForEach(0..<entries.count, id: \.self) { idx in
                    rowView(entries[idx], idx: idx)
                }
            }
            .padding(5)
            .frame(minWidth: minWidth, maxWidth: maxWidth, alignment: .leading)
            .background(palette.cardSurface)
            .preferredColorScheme(palette.isDark ? .dark : .light)
            .presentationCompactAdaptation(.popover)
            .presentationBackground(palette.cardSurface)
        }
    }

    @ViewBuilder
    private func rowView(_ entry: V1PopEntry, idx: Int) -> some View {
        switch entry {
        case .divider:
            palette.div().padding(.vertical, 3)
        case .section(let title, let icon, let tip, let action):
            HStack(spacing: 6) {
                Text(title)
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundColor(palette.textTertiary)
                Spacer(minLength: 4)
                if let icon, let action {
                    Button {
                        isPresented = false
                        action()
                    } label: {
                        flxActionIcon(icon, size: 12, color: palette.textSecondary)
                            .frame(width: 18, height: 18)
                    }
                    .buttonStyle(.plain)
                    .help(tip.isEmpty ? Text("") : Text(verbatim: tip))
                }
            }
            .padding(.horizontal, 8)
            .padding(.top, 5)
            .padding(.bottom, 2)
        case .item(let title, let subtitle, let count, let selected, let showCheck, let destructive, let disabled, let action):
            let isHov = hoveredIdx == idx
            let fg: Color = destructive
                ? palette.statusRed
                : (selected ? palette.textPrimary : (isHov ? palette.textPrimary : palette.textSecondary))
            let bg: Color = selected
                ? palette.rowSelectedFill
                : (isHov ? palette.rowHoverFill : .clear)
            Button {
                isPresented = false
                action()
            } label: {
                HStack(alignment: subtitle == nil ? .center : .top, spacing: 10) {
                    VStack(alignment: .leading, spacing: 1.5) {
                        Text(title)
                            .font(.system(size: 12, weight: selected ? .semibold : .regular))
                            .foregroundColor(fg)
                            .lineLimit(1)
                        if let subtitle, !subtitle.isEmpty {
                            Text(subtitle)
                                .font(.system(size: 10.5, weight: .regular))
                                .foregroundColor(palette.textTertiary)
                                .lineLimit(2)
                        }
                    }
                    Spacer(minLength: 6)
                    if let count, !count.isEmpty {
                        Text(count)
                            .font(.system(size: 11, weight: .regular))
                            .monospacedDigit()
                            .foregroundColor(palette.textTertiary)
                    }
                    if showCheck && selected {
                        flxActionIcon(.check, size: 12, color: palette.textPrimary)
                    }
                }
                .padding(.horizontal, 8)
                .padding(.vertical, subtitle == nil ? 5 : 5.5)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(bg, in: flxRR(6))
                .contentShape(flxRR(6))
            }
            .buttonStyle(.plain)
            .disabled(disabled)
            .opacity(disabled ? 0.45 : 1.0)
            .onHover { h in hoveredIdx = h ? idx : (hoveredIdx == idx ? -1 : hoveredIdx) }
        }
    }
}

private struct _V1CustomPopHostView: View {
    let palette: FlxCraftPalette
    let accessibilityLabel: String
    let help: String
    let label: (_ isOpen: Bool) -> AnyView
    let content: (_ dismiss: @escaping () -> Void) -> AnyView

    @State private var isPresented: Bool = false

    var body: some View {
        Button {
            isPresented.toggle()
        } label: {
            label(isPresented)
        }
        .buttonStyle(.plain)
        .flxCursor(.pointingHand)
        .accessibilityLabel(accessibilityLabel)
        .help(help.isEmpty ? Text("") : Text(verbatim: help))
        .popover(isPresented: $isPresented, attachmentAnchor: .rect(.bounds), arrowEdge: .bottom) {
            content { isPresented = false }
                .padding(5)
                .background(palette.cardSurface)
                .preferredColorScheme(palette.isDark ? .dark : .light)
                .presentationCompactAdaptation(.popover)
                .presentationBackground(palette.cardSurface)
        }
    }
}

/// True multi-line wrapping flow layout for expanded rule address/app chips (`flex-wrap: wrap; gap: 5px`).
struct V1WrapChipLayout: Layout {
    var spacing: CGFloat = 5

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxW = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var lineH: CGFloat = 0
        for sub in subviews {
            let sz = sub.sizeThatFits(.unspecified)
            if x > 0 && x + sz.width > maxW {
                x = 0
                y += lineH + spacing
                lineH = 0
            }
            x += sz.width + spacing
            lineH = max(lineH, sz.height)
        }
        return CGSize(width: proposal.width ?? max(0, x - spacing), height: y + lineH)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        var y = bounds.minY
        var lineH: CGFloat = 0
        for sub in subviews {
            let sz = sub.sizeThatFits(.unspecified)
            if x > bounds.minX && x + sz.width > bounds.maxX {
                x = bounds.minX
                y += lineH + spacing
                lineH = 0
            }
            sub.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(sz))
            x += sz.width + spacing
            lineH = max(lineH, sz.height)
        }
    }
}

/// Pure ASCII-computed regional indicator flag from a 2-letter ISO-3166 code (zero raw emoji in source).
func v1RegionFlag(forNodeName rawName: String, server: String = "") -> (iso: String, flag: String)? {
    let low = rawName.lowercased()
    let patterns: [(String, [String])] = [
        ("HK", ["香港", "hong kong", "hongkong", " hk", "hk-", "hk_", "hk ", "[hk]", "hkg"]),
        ("TW", ["台湾", "台灣", "taiwan", " tw", "tw-", "tw_", "tw ", "[tw]", "tpe"]),
        ("JP", ["日本", "东京", "東京", "大阪", "japan", "tokyo", "osaka", " jp", "jp-", "jp_", "jp ", "[jp]", "nrt", "kix"]),
        ("SG", ["新加坡", "狮城", "singapore", " sg", "sg-", "sg_", "sg ", "[sg]", "sin"]),
        ("US", ["美国", "美國", "洛杉矶", "硅谷", "西雅图", "纽约", "united states", "america", "los angeles", "san jose", "seattle", " us", "us-", "us_", "us ", "[us]", "lax", "sjc"]),
        ("KR", ["韩国", "韓國", "首尔", "korea", "seoul", " kr", "kr-", "kr_", "kr ", "[kr]", "icn"]),
        ("GB", ["英国", "英國", "伦敦", "united kingdom", "britain", "london", " uk", "uk-", "gb-", "[uk]", "[gb]", "lhr"]),
        ("DE", ["德国", "德國", "法兰克福", "germany", "frankfurt", " de", "de-", "de_", "[de]", "fra"]),
        ("FR", ["法国", "法國", "巴黎", "france", "paris", " fr", "fr-", "[fr]", "cdg"]),
        ("NL", ["荷兰", "荷蘭", "阿姆斯特丹", "netherlands", "amsterdam", " nl", "nl-", "[nl]", "ams"]),
        ("CA", ["加拿大", "多伦多", "温哥华", "canada", "toronto", "vancouver", " ca", "ca-", "[ca]"]),
        ("AU", ["澳大利亚", "澳洲", "悉尼", "australia", "sydney", " au", "au-", "[au]", "syd"]),
        ("IN", ["印度", "孟买", "india", "mumbai", " in-", "[in]"]),
        ("TR", ["土耳其", "turkey", "istanbul", " tr-", "[tr]"]),
        ("RU", ["俄罗斯", "俄羅斯", "russia", "moscow", " ru-", "[ru]"]),
        ("MY", ["马来西亚", "馬來西亞", "malaysia", " my-", "[my]"]),
        ("TH", ["泰国", "泰國", "thailand", "bangkok", " th-", "[th]"]),
        ("VN", ["越南", "vietnam", " vn-", "[vn]"]),
        ("PH", ["菲律宾", "philippines", " ph-", "[ph]"]),
        ("CH", ["瑞士", "switzerland", "zurich", " ch-", "[ch]"])
    ]
    let padded = " " + low + " "
    for (iso, keys) in patterns {
        for k in keys {
            if padded.contains(k) {
                return (iso, _isoToRegionalFlag(iso))
            }
        }
    }
    let srvLow = server.lowercased()
    if srvLow.hasSuffix(".hk") { return ("HK", _isoToRegionalFlag("HK")) }
    if srvLow.hasSuffix(".jp") { return ("JP", _isoToRegionalFlag("JP")) }
    if srvLow.hasSuffix(".sg") { return ("SG", _isoToRegionalFlag("SG")) }
    if srvLow.hasSuffix(".tw") { return ("TW", _isoToRegionalFlag("TW")) }
    return nil
}

private func _isoToRegionalFlag(_ iso: String) -> String {
    let base: UInt32 = 0x1F1E6
    var scalars = String.UnicodeScalarView()
    for b in iso.uppercased().utf8 where b >= 65 && b <= 90 {
        if let sc = UnicodeScalar(base + UInt32(b - 65)) {
            scalars.append(sc)
        }
    }
    return String(scalars)
}
