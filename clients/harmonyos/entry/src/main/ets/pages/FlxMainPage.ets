// SPDX-License-Identifier: Apache-2.0

import { FLX_THEME_IDS, FlxHarmonyPalette, FlxThemeId, resolveHarmonyPalette } from '../theme/FlxThemeTokens';

type DeviceBreakpoint = 'phone' | 'pc' | 'tv';

interface DistributedProfilePayload {
  schemaVersion: number;
  routingMode: string;
  exitIso: string;
  exitCity: string;
  themeId: FlxThemeId;
  locale: string;
}

/**
 * Responsive HarmonyOS NEXT ArkUI page serving Phone, PC (2in1), and Smart TV:
 * - Phone: 48vp touch targets, 16vp inputs, 3:1 control stage.
 * - PC: 68vp rail cadence, docked layout.
 * - TV: 5% overscan safe margin (54vp block / 96vp inline), 0vp hairlines, 3vp focus ring, >= 24fp body.
 * - Supports distributed profile continuation across HarmonyOS devices.
 */
@Entry
@Component
struct FlxMainPage {
  @State breakpoint: DeviceBreakpoint = 'phone';
  @State themePreference: FlxThemeId = 'system';
  @State systemDark: boolean = true;
  @State connected: boolean = false;
  @State routingMode: string = 'rule';
  @State exitIso: string = 'JP';
  @State exitCity: string = 'Tokyo';
  @State rttMs: number = 38;
  @State activeAiLeases: number = 0;
  @State locale: string = 'system';
  @State focusedControl: string = 'power';

  private currentPalette(): FlxHarmonyPalette {
    return resolveHarmonyPalette(this.themePreference, this.systemDark);
  }

  private isTv(): boolean {
    return this.breakpoint === 'tv';
  }

  /** Serializes portable profile state for HarmonyOS distributed continuation (`onContinue`). */
  exportDistributedPayload(): string {
    const payload: DistributedProfilePayload = {
      schemaVersion: 1,
      routingMode: this.routingMode,
      exitIso: this.exitIso,
      exitCity: this.exitCity,
      themeId: this.themePreference,
      locale: this.locale
    };
    return JSON.stringify(payload);
  }

  build() {
    const palette = this.currentPalette();
    const padInline = this.isTv() ? 96 : 20;
    const padBlock = this.isTv() ? 54 : 20;
    const bodySize = this.isTv() ? 24 : 15;
    const headingSize = this.isTv() ? 38 : 28;
    const controlHeight = this.isTv() ? 68 : 48;

    Column({ space: this.isTv() ? 28 : 20 }) {
      // Top bar: brand + 6-theme cycler + anti-lost BCP-47 locale indicator
      Row() {
        Text('flx')
          .fontSize(this.isTv() ? 28 : 18)
          .fontWeight(FontWeight.Medium)
          .fontColor(palette.textPrimary)
        Blank()
        Button(this.themePreference)
          .height(controlHeight)
          .fontSize(this.isTv() ? 20 : 13)
          .fontColor(palette.textSecondary)
          .backgroundColor(palette.bgSubtle)
          .onClick(() => {
            const idx = FLX_THEME_IDS.indexOf(this.themePreference);
            this.themePreference = FLX_THEME_IDS[(idx + 1) % FLX_THEME_IDS.length];
          })
      }
      .width('100%')

      // Primary Control Stage (~75% visual weight)
      Column({ space: this.isTv() ? 24 : 16 }) {
        Row({ space: 12 }) {
          Text(this.exitIso)
            .fontSize(this.isTv() ? 24 : 13)
            .fontWeight(FontWeight.Medium)
            .fontColor(palette.textPrimary)
            .backgroundColor(palette.bgSubtle)
            .padding({ left: 10, right: 10, top: 4, bottom: 4 })
            .borderRadius(6)
          Text(this.exitCity)
            .fontSize(headingSize)
            .fontWeight(FontWeight.Medium)
            .fontColor(palette.textPrimary)
        }

        Text(this.connected ? `${this.rttMs} ms  VLESS  198.18.0.1` : 'Disconnected')
          .fontSize(bodySize)
          .fontColor(palette.textSecondary)

        Button(this.connected ? 'Disconnect' : 'Connect')
          .width('100%')
          .height(this.isTv() ? 72 : 50)
          .fontSize(this.isTv() ? 24 : 16)
          .fontWeight(FontWeight.Medium)
          .fontColor(palette.accentContrast)
          .backgroundColor(palette.accent)
          .borderRadius(12)
          .borderWidth(this.isTv() && this.focusedControl === 'power' ? 3 : 0)
          .borderColor(palette.accent)
          .onFocus(() => { this.focusedControl = 'power'; })
          .onClick(() => { this.connected = !this.connected; })

        Row({ space: this.isTv() ? 24 : 6 }) {
          ForEach(['rule', 'global', 'direct'], (mode: string) => {
            Button(mode)
              .layoutWeight(1)
              .height(controlHeight)
              .fontSize(this.isTv() ? 22 : 14)
              .fontColor(this.routingMode === mode ? palette.textPrimary : palette.textSecondary)
              .backgroundColor(this.routingMode === mode ? palette.bgRaised : palette.bgElevated)
              .borderRadius(10)
              .borderWidth(this.isTv() && this.focusedControl === mode ? 3 : 0)
              .borderColor(palette.accent)
              .onFocus(() => { this.focusedControl = mode; })
              .onClick(() => { this.routingMode = mode; })
          })
        }
        .width('100%')
      }
      .width('100%')
      .alignItems(HorizontalAlign.Start)

      // Secondary row: Hairline on Phone/PC, pure tonal elevation (0vp border) on TV
      Row() {
        Text('AI Temporary Leases')
          .fontSize(bodySize)
          .fontColor(palette.textPrimary)
        Blank()
        if (this.activeAiLeases === 0) {
          Text('None active')
            .fontSize(this.isTv() ? 22 : 13)
            .fontColor(palette.textSecondary)
        } else {
          Button('Preempt & Rollback')
            .height(controlHeight)
            .fontSize(this.isTv() ? 22 : 13)
            .fontColor(palette.statusAmber)
            .backgroundColor(Color.Transparent)
            .onClick(() => { this.activeAiLeases = 0; })
        }
      }
      .width('100%')
      .padding({ top: 12, bottom: 12, left: this.isTv() ? 20 : 0, right: this.isTv() ? 20 : 0 })
      .backgroundColor(this.isTv() ? palette.bgElevated : Color.Transparent)
      .borderRadius(this.isTv() ? 12 : 0)
      .borderWidth(this.isTv() ? 0 : { top: 1, bottom: 1 })
      .borderColor(palette.borderHairline)
    }
    .width('100%')
    .height('100%')
    .backgroundColor(palette.bgCanvas)
    .padding({ left: padInline, right: padInline, top: padBlock, bottom: padBlock })
  }
}
