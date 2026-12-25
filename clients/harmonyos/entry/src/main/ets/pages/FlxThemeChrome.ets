// SPDX-License-Identifier: Apache-2.0

import {
  FLX_THEME_IDS,
  FlxHarmonyPalette,
  FlxThemeId,
  nextThemeId,
  themeTooltip
} from '../theme/FlxThemeTokens';
import {
  DESKTOP_FOOTER_NAV,
  DESKTOP_PRIMARY_NAV,
  FlxV1NavTab,
  MOBILE_BOTTOM_TABS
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

/**
 * Pure-vector 24x24 theme mode icon matching `themeModeIconSvg()` in `flx-design.html`:
 * monitor (`系统`), 8-ray sun (`浅色`), crescent moon (`深色`). Zero emoji.
 */
@Builder
export function FlxHarmonyThemeIconBuilder(
  mode: FlxThemeId,
  iconSize: number,
  strokeColor: string,
  lineStrokeWidth: number
) {
  Shape() {
    Path().commands(themeIconCommands(mode))
  }
  .viewPort({ x: 0, y: 0, width: 24, height: 24 })
  .width(iconSize)
  .height(iconSize)
  .fill(Color.Transparent)
  .stroke(strokeColor)
  .strokeWidth(lineStrokeWidth)
  .strokeLineCap(LineCapStyle.Round)
  .strokeLineJoin(LineJoinStyle.Round)
}

/**
 * Approved frameless-above sidebar bottom quick theme switcher (`[ monitor | sun | moon ]`)
 * for HarmonyOS 2in1 PC & Tablet (`主题：系统 / 浅色 / 深色`).
 * Zero horizontal divider line above it; collapses cleanly to a single cycle icon button.
 */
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
        FlxHarmonyThemeIconBuilder(this.themePreference, 17, this.palette.textSecondary, 1.4)
      }
      .width('100%')
      .height(36)
      .backgroundColor(Color.Transparent)
      .borderRadius(7)
      .accessibilityText(themeTooltip(this.themePreference, this.locale))
      .onClick(() => {
        this.selectMode(nextThemeId(this.themePreference));
      })
    } else {
      Row({ space: 2 }) {
        ForEach(FLX_THEME_IDS as FlxThemeId[], (mode: FlxThemeId) => {
          Button({ type: ButtonType.Normal }) {
            FlxHarmonyThemeIconBuilder(
              mode,
              13.5,
              this.themePreference === mode ? this.palette.textPrimary : this.palette.textSecondary,
              1.65
            )
          }
          .layoutWeight(1)
          .height(24)
          .backgroundColor(this.themePreference === mode ? this.palette.bgSegActive : Color.Transparent)
          .borderWidth(this.themePreference === mode ? this.palette.hairlineVp : 0)
          .borderColor(this.palette.borderHairline)
          .borderRadius(5)
          .accessibilityText(themeTooltip(mode, this.locale))
          .onClick(() => {
            this.selectMode(mode);
          })
        }, (mode: FlxThemeId) => mode)
      }
      .width('100%')
      .padding(2)
      .margin({ top: 6 })
      .backgroundColor(this.palette.bgTrack)
      .borderWidth(this.palette.hairlineVp)
      .borderColor(this.palette.borderHairline)
      .borderRadius(7)
    }
  }
}

/**
 * Phone & Tablet top navigation chrome header (`#FFFFFF` Light / `#131313` Dark)
 * separated cleanly by a crisp hairline border from `#ECECEC` / `#0A0A0A` canvas.
 */
@Component
export struct FlxMobileTopChromeHeader {
  @Prop palette: FlxHarmonyPalette;
  @Prop title: string = 'flx';
  @Prop showAction: boolean = false;
  @Prop actionLabel: string = '';
  onAction?: () => void;

  build() {
    Row() {
      Text(this.title)
        .fontSize(17)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.palette.systemBarContent)
      Blank()
      if (this.showAction && this.actionLabel.length > 0) {
        Button(this.actionLabel)
          .height(30)
          .fontSize(12)
          .fontColor(this.palette.accentContrast)
          .backgroundColor(this.palette.accent)
          .borderRadius(15)
          .onClick(() => {
            if (this.onAction) {
              this.onAction();
            }
          })
      }
    }
    .width('100%')
    .height(48)
    .padding({ left: 16, right: 16 })
    .backgroundColor(this.palette.mobileChromeBg)
    .borderWidth({ bottom: this.palette.hairlineVp })
    .borderColor(this.palette.borderHairline)
  }
}

/**
 * Phone bottom 5-tab bar (`#FFFFFF` Light / `#131313` Dark)
 * separated cleanly by a crisp top hairline border from `#ECECEC` / `#0A0A0A` canvas.
 */
@Component
export struct FlxMobileBottomTabBar {
  @Prop palette: FlxHarmonyPalette;
  @Link activeTab: FlxV1NavTab;

  build() {
    Row({ space: 2 }) {
      ForEach(MOBILE_BOTTOM_TABS as FlxV1NavTab[], (tab: FlxV1NavTab) => {
        Column() {
          Text(tab)
            .fontSize(11)
            .minFontSize(9)
            .maxFontSize(11)
            .maxLines(1)
            .textOverflow({ overflow: TextOverflow.Ellipsis })
            .fontWeight(this.activeTab === tab ? FontWeight.Medium : FontWeight.Regular)
            .fontColor(this.activeTab === tab ? this.palette.textPrimary : this.palette.textSecondary)
        }
        .layoutWeight(1)
        .height(48)
        .padding({ left: 2, right: 2 })
        .justifyContent(FlexAlign.Center)
        .alignItems(HorizontalAlign.Center)
        .backgroundColor(this.activeTab === tab ? this.palette.bgSidebarActive : Color.Transparent)
        .borderRadius(8)
        .onClick(() => { this.activeTab = tab; })
      }, (tab: FlxV1NavTab) => tab)
    }
    .width('100%')
    .padding(6)
    .backgroundColor(this.palette.mobileChromeBg)
    .borderWidth({ top: this.palette.hairlineVp })
    .borderColor(this.palette.borderHairline)
  }
}

/**
 * Tablet / 2in1 PC full-bleed sidebar with collapse toggle + frameless-above bottom quick theme switcher.
 */
@Component
export struct FlxDesktopSidebar {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link activeTab: FlxV1NavTab;
  @Link settingsOpen: boolean;
  @Link themePreference: FlxThemeId;
  @Link isCollapsed: boolean;
  onThemeChanged?: (next: FlxThemeId) => void;

  build() {
    Column({ space: 2 }) {
      Row() {
        if (!this.isCollapsed) {
          Text('flx').fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Blank()
        }
        Button(this.isCollapsed ? '>' : '<')
          .width(28).height(28).fontSize(11)
          .fontColor(this.palette.textSecondary).backgroundColor(Color.Transparent)
          .onClick(() => { this.isCollapsed = !this.isCollapsed; })
      }.width('100%').padding({ left: 8, right: 4, top: 8, bottom: 10 })

      ForEach(DESKTOP_PRIMARY_NAV as FlxV1NavTab[], (tab: FlxV1NavTab) => {
        Button(this.isCollapsed ? tab.substring(0, 1).toUpperCase() : tab).width('100%').height(36)
          .fontColor(this.activeTab === tab ? this.palette.textPrimary : this.palette.textSecondary)
          .backgroundColor(this.activeTab === tab ? this.palette.bgSidebarActive : Color.Transparent)
          .borderRadius(7)
          .onClick(() => { this.activeTab = tab; })
      }, (tab: FlxV1NavTab) => tab)
      Blank()
      ForEach(DESKTOP_FOOTER_NAV as FlxV1NavTab[], (tab: FlxV1NavTab) => {
        Button(this.isCollapsed ? tab.substring(0, 1).toUpperCase() : tab).width('100%').height(36)
          .fontColor(this.palette.textSecondary).backgroundColor(Color.Transparent).borderRadius(7)
          .onClick(() => {
            if (tab === 'settings') { this.settingsOpen = true; } else { this.activeTab = tab; }
          })
      }, (tab: FlxV1NavTab) => tab)
      FlxSidebarThemeSwitcher({
        palette: this.palette,
        locale: this.locale,
        themePreference: $themePreference,
        isCollapsed: this.isCollapsed,
        onSelectTheme: (next: FlxThemeId) => {
          if (this.onThemeChanged) {
            this.onThemeChanged(next);
          }
        }
      })
    }
    .width(this.isCollapsed ? 72 : 156).height('100%').padding(8).backgroundColor(this.palette.bgSidebar)
    .borderWidth({ right: this.palette.hairlineVp }).borderColor(this.palette.borderHairline)
  }
}
