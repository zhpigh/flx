// SPDX-License-Identifier: Apache-2.0

import { AbilityConstant, Configuration, ConfigurationConstant, UIAbility, Want } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';
import {
  FlxThemeId,
  buildSystemBarProperties,
  resolveHarmonyPalette
} from '../theme/FlxThemeTokens';

/**
 * HarmonyOS NEXT / PC / TV EntryAbility supporting distributed continuation
 * (`onContinue`) across HarmonyOS phones, tablets, 2-in-1 PCs, and smart TVs,
 * plus exact owner-approved Light `#FFFFFF` / Dark `#131313` system bar chrome.
 */
export default class EntryAbility extends UIAbility {
  private lastDistributedPayload: string = '{}';
  private mainWindow: window.Window | null = null;
  private systemDark: boolean = false;

  private applySystemBarChrome(preference: FlxThemeId): void {
    if (!this.mainWindow) {
      return;
    }
    const palette = resolveHarmonyPalette(preference, this.systemDark);
    const props = buildSystemBarProperties(palette);
    this.mainWindow.setWindowSystemBarProperties({
      statusBarColor: props.statusBarColor,
      statusBarContentColor: props.statusBarContentColor,
      navigationBarColor: props.navigationBarColor,
      navigationBarContentColor: props.navigationBarContentColor
    }).catch(() => {
      // Ignore transient window lifecycle errors when backgrounded.
    });
  }

  onCreate(want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    const incoming = want.parameters?.['flxDistributedProfile'] as string | undefined;
    if (incoming) {
      this.lastDistributedPayload = incoming;
    }
    this.systemDark = this.context.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    AppStorage.setOrCreate<boolean>('flxSystemDark', this.systemDark);
    AppStorage.setOrCreate<FlxThemeId>('flxThemePreference', 'system');
  }

  onConfigurationUpdate(newConfig: Configuration): void {
    this.systemDark = newConfig.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    AppStorage.setOrCreate<boolean>('flxSystemDark', this.systemDark);
    const pref = AppStorage.get<FlxThemeId>('flxThemePreference') ?? 'system';
    this.applySystemBarChrome(pref);
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    windowStage.getMainWindow((_winErr, win) => {
      if (win) {
        this.mainWindow = win;
        AppStorage.setOrCreate<window.Window>('flxMainWindow', win);
        const pref = AppStorage.get<FlxThemeId>('flxThemePreference') ?? 'system';
        this.applySystemBarChrome(pref);
      }
    });
    windowStage.loadContent('pages/FlxMainPage', (_err) => {
      const pref = AppStorage.get<FlxThemeId>('flxThemePreference') ?? 'system';
      this.applySystemBarChrome(pref);
    });
  }

  onContinue(wantParam: Record<string, Object>): AbilityConstant.OnContinueResult {
    wantParam['flxDistributedProfile'] = this.lastDistributedPayload;
    return AbilityConstant.OnContinueResult.AGREE;
  }
}
