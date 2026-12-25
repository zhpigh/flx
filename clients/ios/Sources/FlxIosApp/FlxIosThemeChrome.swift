// SPDX-License-Identifier: Apache-2.0

import Foundation
import FlxIosCore
import FlxIosModels
#if canImport(SwiftUI)
import SwiftUI

/// Pure-vector 24x24 theme mode icons matching `themeModeIconSvg()` in `flx-design.html`:
/// monitor (`系统`), 8-ray sun (`浅色`), and crescent moon (`深色`). Zero emoji.
public struct FlxIosThemeModeIcon: View {
    public let mode: FlxThemeId
    public let size: CGFloat
    public let strokeWidth: CGFloat
    public let color: Color

    public init(mode: FlxThemeId, size: CGFloat = 13.5, strokeWidth: CGFloat = 1.30, color: Color) {
        self.mode = mode
        self.size = size
        self.strokeWidth = strokeWidth
        self.color = color
    }

    public var body: some View {
        Canvas { context, canvasSize in
            let scale = min(canvasSize.width, canvasSize.height) / 24.0
            context.scaleBy(x: scale, y: scale)
            let style = StrokeStyle(lineWidth: strokeWidth, lineCap: .round, lineJoin: .round)
            var p = Path()
            switch mode {
            case .system:
                p.addRoundedRect(in: CGRect(x: 3, y: 4.5, width: 18, height: 12), cornerSize: CGSize(width: 2, height: 2))
                p.move(to: CGPoint(x: 8.5, y: 20))
                p.addLine(to: CGPoint(x: 15.5, y: 20))
                p.move(to: CGPoint(x: 12, y: 16.5))
                p.addLine(to: CGPoint(x: 12, y: 20))
            case .light:
                p.addEllipse(in: CGRect(x: 8, y: 8, width: 8, height: 8))
                for (x1, y1, x2, y2) in [(12, 2.5, 12, 4.5), (12, 19.5, 12, 21.5), (4.93, 4.93, 6.34, 6.34), (17.66, 17.66, 19.07, 19.07), (2.5, 12, 4.5, 12), (19.5, 12, 21.5, 12), (4.93, 19.07, 6.34, 17.66), (17.66, 6.34, 19.07, 4.93)] as [(CGFloat, CGFloat, CGFloat, CGFloat)] {
                    p.move(to: CGPoint(x: x1, y: y1)); p.addLine(to: CGPoint(x: x2, y: y2))
                }
            case .dark:
                p.addArc(center: CGPoint(x: 12.6145, y: 11.3855), radius: 8.2, startAngle: .degrees(22.32), endAngle: .degrees(-112.32), clockwise: false)
                p.addArc(center: CGPoint(x: 14.85, y: 9.15), radius: 7.5660, startAngle: .degrees(-135), endAngle: .degrees(45), clockwise: true)
                p.closeSubpath()
            }
            context.stroke(p, with: .color(color), style: style)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Owner-approved frameless-above iPad sidebar bottom quick theme switcher (`[ monitor | sun | moon ]`):
/// - Expanded: compact 3-segment pill (`主题：系统 / 浅色 / 深色`), zero horizontal divider line above it.
/// - Collapsed: single cycle button cycling `系统 -> 浅色 -> 深色 -> 系统`.
public struct FlxIosSidebarThemeSwitcher: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var themeStore: FlxIosThemeStore
    private let palette: FlxIosPalette
    private let isCollapsed: Bool
    private let locale: String

    public init(
        themeStore: FlxIosThemeStore,
        palette: FlxIosPalette,
        isCollapsed: Bool,
        locale: String = Locale.preferredLanguages.first ?? "en"
    ) {
        self.themeStore = themeStore
        self.palette = palette
        self.isCollapsed = isCollapsed
        self.locale = locale
    }

    public var body: some View {
        let current = themeStore.preference
        let currentTip = current.tooltip(locale: locale)
        if isCollapsed {
            Button(action: { themeStore.cycleTheme() }) {
                FlxIosThemeModeIcon(mode: current, size: 17, strokeWidth: 1.30, color: palette.textSecondary.color)
                    .frame(maxWidth: .infinity)
                    .frame(height: 36)
                    .contentShape(RoundedRectangle(cornerRadius: 7))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(currentTip))
            .help(currentTip)
        } else {
            let px = FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale)
            let activeBorder = palette.isDark ? Color.white.opacity(0.12) : Color.black.opacity(0.09)
            HStack(spacing: 2) {
                ForEach(FlxThemeId.allCases) { mode in
                    let isSelected = (mode == current)
                    let fg = isSelected ? palette.textPrimary.color : palette.textSecondary.color
                    let tip = mode.tooltip(locale: locale)
                    Button(action: { themeStore.select(mode) }) {
                        FlxIosThemeModeIcon(mode: mode, size: 13.5, strokeWidth: 1.30, color: fg)
                            .frame(maxWidth: .infinity)
                            .frame(height: 24)
                            .background(
                                RoundedRectangle(cornerRadius: 5)
                                    .fill(isSelected ? palette.bgSegActive.color : Color.clear)
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: 5)
                                    .stroke(isSelected ? activeBorder : Color.clear, lineWidth: px)
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(tip))
                    .help(tip)
                }
            }
            .padding(2)
            .background(RoundedRectangle(cornerRadius: 7).fill(palette.bgTrack.color))
            .overlay(
                RoundedRectangle(cornerRadius: 7)
                    .stroke(palette.borderHairline.color, lineWidth: px)
            )
            .padding(.top, 6)
        }
    }
}

/// Top status bar + navigation bar chrome for iPhone (Light `#FFFFFF` / Dark `#131313`)
/// separated cleanly from `#ECECEC` / `#0A0A0A` content canvas by a crisp hairline border.
public struct FlxIosMobileTopChromeBar<Trailing: View>: View {
    @Environment(\.displayScale) private var displayScale
    private let title: String
    private let showBrand: Bool
    private let palette: FlxIosPalette
    private let trailing: Trailing

    public init(
        title: String,
        showBrand: Bool = false,
        palette: FlxIosPalette,
        @ViewBuilder trailing: () -> Trailing
    ) {
        self.title = title
        self.showBrand = showBrand
        self.palette = palette
        self.trailing = trailing()
    }

    public var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                if showBrand {
                    FlxIosBrandMark(size: 20, isDark: palette.isDark)
                }
                Text(title)
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundColor(palette.systemBarContent.color)
                Spacer()
                trailing
            }
            .padding(.horizontal, FlxMobileMetrics.stagePaddingPt)
            .frame(minHeight: FlxMobileMetrics.minTouchTargetPt)
            .padding(.vertical, 4)

            Rectangle()
                .fill(palette.borderHairline.color)
                .frame(height: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale))
        }
        .background(palette.mobileChromeBg.color.ignoresSafeArea(edges: .top))
    }
}

/// iPadOS top status bar chrome strip (Light `#FFFFFF` / Dark `#131313`) separated cleanly
/// by a hairline border from the `#ECECEC` / `#0A0A0A` canvas.
public struct FlxIosIpadTopStatusChrome: View {
    @Environment(\.displayScale) private var displayScale
    private let palette: FlxIosPalette
    public init(palette: FlxIosPalette) { self.palette = palette }
    public var body: some View {
        VStack(spacing: 0) {
            Color.clear.frame(height: 0)
            Rectangle().fill(palette.borderHairline.color).frame(height: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale))
        }
        .background(palette.systemBarBg.color.ignoresSafeArea(edges: .top))
    }
}

/// Bottom 4-tab bar chrome for iPhone (`首页 / 代理 / 组网 / 设置`; Feedback lives on the
/// draggable monochrome 40pt floating bubble) with localized labels and press feedback.
public struct FlxIosMobileBottomTabBar: View {
    @Environment(\.displayScale) private var displayScale
    @ObservedObject private var localeStore: FlxIosLocaleStore
    @Binding private var selectedTab: FlxIosTab
    private let palette: FlxIosPalette

    @MainActor public init(selectedTab: Binding<FlxIosTab>, palette: FlxIosPalette, localeStore: FlxIosLocaleStore? = nil) {
        self._selectedTab = selectedTab
        self.palette = palette
        self.localeStore = localeStore ?? FlxIosLocaleStore()
    }

    private var phoneTabs: [FlxIosTab] { [.home, .proxy, .mesh, .settings] }

    public var body: some View {
        VStack(spacing: 0) {
            Rectangle()
                .fill(palette.borderHairline.color)
                .frame(height: FlxMobileMetrics.physicalHairlinePt(displayScale: displayScale))

            HStack(spacing: 4) {
                ForEach(phoneTabs) { tab in
                    let isSelected = (selectedTab == tab)
                    Button(action: { selectedTab = tab }) {
                        VStack(spacing: 3) {
                            Image(systemName: iconName(for: tab))
                                .font(.system(size: 16, weight: isSelected ? .medium : .regular))
                            Text(tabTitle(for: tab))
                                .font(.system(size: 10.5, weight: isSelected ? .semibold : .regular))
                                .lineLimit(1)
                                .minimumScaleFactor(0.75)
                                .allowsTightening(true)
                        }
                        .foregroundColor(isSelected ? palette.textPrimary.color : palette.textSecondary.color)
                        .frame(maxWidth: .infinity, minHeight: FlxMobileMetrics.minTouchTargetPt)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(FlxIosPressFeedbackStyle())
                }
            }
            .padding(.horizontal, 8)
            .padding(.top, 4)
            .padding(.bottom, 6)
        }
        .background(palette.mobileChromeBg.color.ignoresSafeArea(edges: .bottom))
    }

    private func iconName(for tab: FlxIosTab) -> String {
        switch tab {
        case .home: return "house"
        case .proxy: return "network"
        case .mesh: return "point.3.connected.trianglepath.dotted"
        case .feedback: return "bubble.left"
        case .settings: return "slider.horizontal.3"
        }
    }

    private func tabTitle(for tab: FlxIosTab) -> String {
        switch tab {
        case .home: return localeStore.t("首页", en: "Home")
        case .proxy: return localeStore.t("代理", en: "Proxy")
        case .mesh: return localeStore.t("组网", en: "Mesh")
        case .feedback: return localeStore.t("反馈", en: "Feedback")
        case .settings: return localeStore.t("设置", en: "Settings")
        }
    }
}

/// Draggable monochrome 40pt Feedback floating bubble for iPhone (keeps v1 speech bubble icon).
public struct FlxIosFeedbackBubble: View {
    private let palette: FlxIosPalette
    private let accessibilityTitle: String
    private let onTap: () -> Void
    @State private var dragOffset: CGSize = .zero

    public init(palette: FlxIosPalette, accessibilityTitle: String, onTap: @escaping () -> Void) {
        self.palette = palette
        self.accessibilityTitle = accessibilityTitle
        self.onTap = onTap
    }

    public var body: some View {
        Button(action: onTap) {
            Image(systemName: "bubble.left")
                .font(.system(size: 16, weight: .regular))
                .foregroundColor(palette.textPrimary.color)
                .frame(width: 40, height: 40)
                .background(palette.bgElevated.color, in: Circle())
                .overlay(Circle().strokeBorder(palette.borderStrong.color, lineWidth: 0.5))
        }
        .buttonStyle(FlxIosPressFeedbackStyle())
        .accessibilityLabel(accessibilityTitle)
        .offset(dragOffset)
        .gesture(
            DragGesture().onChanged { val in
                dragOffset = val.translation
            }
        )
    }
}

/// Adaptive iPadOS full-bleed sidebar (3 primary nav + footer Feedback/Settings + frameless-above quick theme switcher).
public struct FlxIosIpadSidebar: View {
    @ObservedObject private var themeStore: FlxIosThemeStore
    @ObservedObject private var localeStore: FlxIosLocaleStore
    private let palette: FlxIosPalette
    @Binding private var selectedTab: FlxIosTab
    @Binding private var isCollapsed: Bool
    private let onFeedback: () -> Void
    private let onSettings: () -> Void

    @MainActor public init(
        themeStore: FlxIosThemeStore,
        localeStore: FlxIosLocaleStore? = nil,
        palette: FlxIosPalette,
        selectedTab: Binding<FlxIosTab>,
        isCollapsed: Binding<Bool>,
        onFeedback: @escaping () -> Void,
        onSettings: @escaping () -> Void
    ) {
        self.themeStore = themeStore
        self.localeStore = localeStore ?? FlxIosLocaleStore()
        self.palette = palette
        self._selectedTab = selectedTab
        self._isCollapsed = isCollapsed
        self.onFeedback = onFeedback
        self.onSettings = onSettings
    }

    public var body: some View {
        VStack(alignment: isCollapsed ? .center : .leading, spacing: 2) {
            HStack(spacing: 8) {
                FlxIosBrandMark(size: 20, isDark: palette.isDark)
                if !isCollapsed {
                    Text("flx")
                        .font(.system(size: 15, weight: .semibold))
                        .foregroundColor(palette.textPrimary.color)
                    Spacer()
                }
                Button(action: { isCollapsed.toggle() }) {
                    Image(systemName: isCollapsed ? "sidebar.right" : "sidebar.left")
                        .font(.system(size: 13))
                        .foregroundColor(palette.textSecondary.color)
                }
                .buttonStyle(FlxIosPressFeedbackStyle())
                .accessibilityLabel(isCollapsed ? localeStore.t("展开侧边栏", en: "Expand sidebar") : localeStore.t("收起侧边栏", en: "Collapse sidebar"))
            }
            .padding(.horizontal, isCollapsed ? 4 : 10)
            .padding(.vertical, 14)

            ForEach(FlxV1NavItem.desktopPrimary) { item in
                let tab = mapNavToTab(item)
                sidebarRow(title: navTitle(item), icon: navIcon(item), active: selectedTab == tab) {
                    selectedTab = tab
                }
            }
            Spacer()
            sidebarRow(title: localeStore.t("反馈", en: "Feedback"), icon: "bubble.left", active: false, action: onFeedback)
            sidebarRow(title: localeStore.t("设置", en: "Settings"), icon: "slider.horizontal.3", active: false, action: onSettings)
            FlxIosSidebarThemeSwitcher(themeStore: themeStore, palette: palette, isCollapsed: isCollapsed, locale: localeStore.activeConcreteCode)
        }
        .padding(.horizontal, 8)
        .padding(.bottom, 8)
        .frame(width: isCollapsed ? FlxMobileMetrics.ipadSidebarCollapsedWidthPt : FlxMobileMetrics.ipadSidebarWidthPt)
        .background(palette.bgSidebar.color)
    }

    private func sidebarRow(title: String, icon: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: icon).font(.system(size: 14, weight: .regular))
                if !isCollapsed {
                    Text(title).font(.system(size: 13, weight: active ? .semibold : .regular))
                }
            }
            .foregroundColor(active ? palette.textPrimary.color : palette.textSecondary.color)
            .frame(maxWidth: .infinity, minHeight: 36, alignment: isCollapsed ? .center : .leading)
            .padding(.horizontal, isCollapsed ? 0 : 10)
            .background(active ? palette.bgSidebarActive.color : Color.clear)
            .clipShape(RoundedRectangle(cornerRadius: 7))
        }
        .buttonStyle(FlxIosPressFeedbackStyle())
        .accessibilityLabel(title)
    }

    private func mapNavToTab(_ item: FlxV1NavItem) -> FlxIosTab {
        FlxIosTab(rawValue: item.rawValue) ?? .home
    }

    private func navTitle(_ item: FlxV1NavItem) -> String {
        switch item {
        case .home: return localeStore.t("首页", en: "Home")
        case .proxy: return localeStore.t("代理", en: "Proxy")
        case .mesh: return localeStore.t("组网", en: "Mesh")
        case .feedback: return localeStore.t("反馈", en: "Feedback")
        case .settings: return localeStore.t("设置", en: "Settings")
        }
    }

    private func navIcon(_ item: FlxV1NavItem) -> String {
        switch item {
        case .home: return "house"
        case .proxy: return "network"
        case .mesh: return "point.3.connected.trianglepath.dotted"
        case .feedback: return "bubble.left"
        case .settings: return "slider.horizontal.3"
        }
    }
}
#endif
