// SPDX-License-Identifier: Apache-2.0

import {
  FLX_THEME_IDS, FlxHarmonyPalette, FlxThemeId, nextThemeId, themeTooltip
} from '../theme/FlxThemeTokens';
import { translateHarmony } from '../i18n/FlxHarmonyI18n';
import {
  DESKTOP_FOOTER_NAV, DESKTOP_PRIMARY_NAV, FlxV1NavTab, MOBILE_BOTTOM_TABS
} from '../model/FlxV1Models';

function themeIconCommands(mode: FlxThemeId): string {
  if (mode === 'light') {
    return 'M12 8 A4 4 0 1 0 12 16 A4 4 0 1 0 12 8 Z M12 2.5 V4.5 M12 19.5 V21.5 M4.93 4.93 L6.34 6.34 M17.66 17.66 L19.07 19.07 M2.5 12 H4.5 M19.5 12 H21.5 M4.93 19.07 L6.34 17.66 M17.66 6.34 L19.07 4.93';
  }
  if (mode === 'dark') {
    return 'M20.2 14.5 A8.2 8.2 0 1 1 9.5 3.8 A7.566 7.566 0 0 0 20.2 14.5 Z';
  }
  return 'M5 4.5 H19 A2 2 0 0 1 21 6.5 V14.5 A2 2 0 0 1 19 16.5 H5 A2 2 0 0 1 3 14.5 V6.5 A2 2 0 0 1 5 4.5 Z M8.5 20 H15.5 M12 16.5 V20';
}

function navIconCommands(tab: FlxV1NavTab | 'collapse'): string {
  if (tab === 'home') return 'M3 10.5 L12 3 L21 10.5 V20 H14.5 V14 H9.5 V20 H3 Z';
  if (tab === 'proxy') return 'M12 3 A9 9 0 1 0 12 21 A9 9 0 1 0 12 3 Z M3 12 H21';
  if (tab === 'mesh') return 'M6 6 A2.5 2.5 0 1 0 6 11 A2.5 2.5 0 1 0 6 6 Z M18 6 A2.5 2.5 0 1 0 18 11 A2.5 2.5 0 1 0 18 6 Z M12 15 A2.5 2.5 0 1 0 12 20 A2.5 2.5 0 1 0 12 15 Z';
  if (tab === 'feedback') return 'M4 5 H20 V16 H9 L4 20 Z';
  if (tab === 'settings') return 'M12 8.5 A3.5 3.5 0 1 0 12 15.5 A3.5 3.5 0 1 0 12 8.5 Z M12 3 V5 M12 19 V21 M3 12 H5 M19 12 H21';
  return 'M4 5 H20 V19 H4 Z M9 5 V19';
}

export function localizedNavLabel(tab: FlxV1NavTab, locale: string): string {
  if (tab === 'home') return translateHarmony('首页', 'Home', locale);
  if (tab === 'proxy') return translateHarmony('代理', 'Proxy', locale);
  if (tab === 'mesh') return translateHarmony('组网', 'Mesh', locale);
  if (tab === 'feedback') return translateHarmony('反馈', 'Feedback', locale);
  return translateHarmony('设置', 'Settings', locale);
}

@Builder
export function FlxHarmonyVectorIcon(commands: string, iconSize: number, strokeColor: string, lineStrokeWidth: number) {
  Shape() {
    Path().commands(commands)
  }
  .viewPort({ x: 0, y: 0, width: 24, height: 24 })
  .width(iconSize).height(iconSize)
  .fill(Color.Transparent)
  .stroke(strokeColor)
  .strokeWidth(lineStrokeWidth)
  .strokeLineCap(LineCapStyle.Round)
  .strokeLineJoin(LineJoinStyle.Round)
}

@Builder
export function FlxHarmonyThemeIconBuilder(mode: FlxThemeId, iconSize: number, strokeColor: string, lineStrokeWidth: number) {
  FlxHarmonyVectorIcon(themeIconCommands(mode), iconSize, strokeColor, lineStrokeWidth)
}

@Component
export struct FlxSidebarThemeSwitcher {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link themePreference: FlxThemeId;
  @Prop isCollapsed: boolean = false;
  onSelectTheme?: (next: FlxThemeId) => void;

  private selectMode(next: FlxThemeId): void {
    this.themePreference = next;
    if (this.onSelectTheme) {
      this.onSelectTheme(next);
    }
  }

  build() {
    if (this.isCollapsed) {
      Button({ type: ButtonType.Normal }) {
        FlxHarmonyThemeIconBuilder(this.themePreference, 17, this.palette.textSecondary, 1.3)
      }
      .width('100%').height(36).backgroundColor(Color.Transparent).borderRadius(7)
      .accessibilityText(themeTooltip(this.themePreference, this.locale))
      .onClick(() => { this.selectMode(nextThemeId(this.themePreference)); })
    } else {
      Row({ space: 2 }) {
        ForEach(FLX_THEME_IDS as FlxThemeId[], (mode: FlxThemeId) => {
          Button({ type: ButtonType.Normal }) {
            FlxHarmonyThemeIconBuilder(mode, 13.5, this.themePreference === mode ? this.palette.textPrimary : this.palette.textSecondary, 1.3)
          }
          .layoutWeight(1).height(24)
          .backgroundColor(this.themePreference === mode ? this.palette.bgSegActive : Color.Transparent)
          .borderWidth(this.themePreference === mode ? this.palette.hairlinePx : 0)
          .borderColor(this.palette.borderHairline).borderRadius(5)
          .accessibilityText(themeTooltip(mode, this.locale))
          .onClick(() => { this.selectMode(mode); })
        }, (mode: FlxThemeId) => mode)
      }
      .width('100%').padding(2).margin({ top: 6 })
      .backgroundColor(this.palette.bgTrack)
      .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(7)
    }
  }
}

/**
 * Phone top chrome header with neutral top-right `[ + ]` menu (`扫一扫`, `添加订阅或节点`, `添加设备`).
 */
@Component
export struct FlxMobileTopChromeHeader {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Prop title: string = 'flx';
  @Prop showPlusMenu: boolean = false;
  onScanQr: () => void = () => {};
  onAddProxy: () => void = () => {};
  onAddDevice: () => void = () => {};

  build() {
    Row() {
      Text(this.title).fontSize(17).fontWeight(FontWeight.Medium).fontColor(this.palette.systemBarContent)
      Blank()
      if (this.showPlusMenu) {
        Button('+')
          .width(32).height(32).fontSize(16)
          .fontColor(this.palette.textPrimary).backgroundColor(this.palette.bgSubtle).borderRadius(8)
          .bindMenu([
            { value: translateHarmony('扫一扫', 'Scan QR Code', this.locale), action: () => { this.onScanQr(); } },
            { value: translateHarmony('添加订阅或节点', 'Add Subscription or Node', this.locale), action: () => { this.onAddProxy(); } },
            { value: translateHarmony('添加设备', 'Add Device', this.locale), action: () => { this.onAddDevice(); } }
          ])
      }
    }
    .width('100%').height(48).padding({ start: { value: 16, unit: LengthUnit.VP }, end: { value: 16, unit: LengthUnit.VP } })
    .backgroundColor(this.palette.mobileChromeBg)
    .borderWidth({ bottom: this.palette.hairlinePx }).borderColor(this.palette.borderHairline)
  }
}

/**
 * Phone 4-tab bottom bar (`首页 / 代理 / 组网 / 设置` with 1.3vp monochrome vector icons — zero raw enum keys!).
 */
@Component
export struct FlxMobileBottomTabBar {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link activeTab: FlxV1NavTab;

  build() {
    Row({ space: 2 }) {
      ForEach(MOBILE_BOTTOM_TABS as FlxV1NavTab[], (tab: FlxV1NavTab) => {
        Column({ space: 2 }) {
          FlxHarmonyVectorIcon(
            navIconCommands(tab), 16,
            this.activeTab === tab ? this.palette.textPrimary : this.palette.textSecondary, 1.3
          )
          Text(localizedNavLabel(tab, this.locale))
            .fontSize(10.5).maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis })
            .fontWeight(this.activeTab === tab ? FontWeight.Medium : FontWeight.Regular)
            .fontColor(this.activeTab === tab ? this.palette.textPrimary : this.palette.textSecondary)
        }
        .layoutWeight(1).height(50).justifyContent(FlexAlign.Center).alignItems(HorizontalAlign.Center)
        .backgroundColor(this.activeTab === tab ? this.palette.bgSidebarActive : Color.Transparent)
        .borderRadius(8)
        .stateStyles({ pressed: { .opacity(0.72) }, normal: { .opacity(1.0) } })
        .onClick(() => { this.activeTab = tab; })
      }, (tab: FlxV1NavTab) => tab)
    }
    .width('100%').padding(6)
    .backgroundColor(this.palette.mobileChromeBg)
    .borderWidth({ top: this.palette.hairlinePx }).borderColor(this.palette.borderHairline)
  }
}

/** Draggable monochrome 40vp Feedback floating bubble for HarmonyOS Phone (speech icon). */
@Component
export struct FlxHarmonyFeedbackBubble {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @State offsetX: number = 0;
  @State offsetY: number = 0;
  onTap: () => void = () => {};

  build() {
    Button({ type: ButtonType.Circle }) {
      FlxHarmonyVectorIcon(navIconCommands('feedback'), 16, this.palette.textPrimary, 1.3)
    }
    .width(40).height(40)
    .backgroundColor(this.palette.bgElevated)
    .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderStrong)
    .accessibilityText(translateHarmony('反馈', 'Feedback', this.locale))
    .translate({ x: this.offsetX, y: this.offsetY })
    .gesture(PanGesture().onActionUpdate((ev: GestureEvent) => {
      this.offsetX = ev.offsetX;
      this.offsetY = ev.offsetY;
    }))
    .onClick(() => { this.onTap(); })
  }
}

/**
 * Tablet / 2in1 PC full-bleed sidebar with 1.3vp monochrome vector icons, vector collapse toggle,
 * localized labels, logical end border, and frameless-above bottom quick theme switcher.
 */
@Component
export struct FlxDesktopSidebar {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link activeTab: FlxV1NavTab;
  @Link settingsOpen: boolean;
  @Link themePreference: FlxThemeId;
  @Link isCollapsed: boolean;
  @Prop sidebarWidthVp: number = 168;
  onThemeChanged?: (next: FlxThemeId) => void;

  build() {
    Column({ space: 2 }) {
      Row() {
        if (!this.isCollapsed) {
          Text('flx').fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Blank()
        }
        Button({ type: ButtonType.Normal }) {
          FlxHarmonyVectorIcon(navIconCommands('collapse'), 15, this.palette.textSecondary, 1.3)
        }
        .width(28).height(28).backgroundColor(Color.Transparent).borderRadius(6)
        .onClick(() => { this.isCollapsed = !this.isCollapsed; })
      }.width('100%').padding({ top: 8, bottom: 10 })

      ForEach(DESKTOP_PRIMARY_NAV as FlxV1NavTab[], (tab: FlxV1NavTab) => {
        Row({ space: 8 }) {
          FlxHarmonyVectorIcon(navIconCommands(tab), 15, this.activeTab === tab ? this.palette.textPrimary : this.palette.textSecondary, 1.3)
          if (!this.isCollapsed) {
            Text(localizedNavLabel(tab, this.locale)).fontSize(13)
              .fontColor(this.activeTab === tab ? this.palette.textPrimary : this.palette.textSecondary)
          }
        }
        .width('100%').height(36).padding({ left: 10, right: 10 })
        .justifyContent(this.isCollapsed ? FlexAlign.Center : FlexAlign.Start)
        .backgroundColor(this.activeTab === tab ? this.palette.bgSidebarActive : Color.Transparent).borderRadius(7)
        .onClick(() => { this.activeTab = tab; })
      }, (tab: FlxV1NavTab) => tab)

      Blank()
      ForEach(DESKTOP_FOOTER_NAV as FlxV1NavTab[], (tab: FlxV1NavTab) => {
        Row({ space: 8 }) {
          FlxHarmonyVectorIcon(navIconCommands(tab), 15, this.palette.textSecondary, 1.3)
          if (!this.isCollapsed) {
            Text(localizedNavLabel(tab, this.locale)).fontSize(13).fontColor(this.palette.textSecondary)
          }
        }
        .width('100%').height(36).padding({ left: 10, right: 10 })
        .justifyContent(this.isCollapsed ? FlexAlign.Center : FlexAlign.Start)
        .borderRadius(7)
        .onClick(() => {
          if (tab === 'settings') { this.settingsOpen = true; } else { this.activeTab = tab; }
        })
      }, (tab: FlxV1NavTab) => tab)

      FlxSidebarThemeSwitcher({
        palette: this.palette, locale: this.locale, themePreference: $themePreference,
        isCollapsed: this.isCollapsed, onSelectTheme: this.onThemeChanged
      })
    }
    .width(this.isCollapsed ? 72 : Math.max(156, Math.min(260, this.sidebarWidthVp))).height('100%').padding(8).backgroundColor(this.palette.bgSidebar)
    .borderWidth({ end: { value: 0.5, unit: LengthUnit.VP } }).borderColor(this.palette.borderHairline)
  }
}
