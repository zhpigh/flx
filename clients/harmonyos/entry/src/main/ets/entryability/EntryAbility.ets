// SPDX-License-Identifier: Apache-2.0

import { AbilityConstant, UIAbility, Want } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';

/**
 * HarmonyOS NEXT / PC / TV EntryAbility supporting distributed continuation
 * (`onContinue`) across HarmonyOS phones, tablets, 2-in-1 PCs, and smart TVs.
 */
export default class EntryAbility extends UIAbility {
  private lastDistributedPayload: string = '{}';

  onCreate(want: Want, _launchParam: AbilityConstant.LaunchParam): void {
    const incoming = want.parameters?.['flxDistributedProfile'] as string | undefined;
    if (incoming) {
      this.lastDistributedPayload = incoming;
    }
  }

  onWindowStageCreate(windowStage: window.WindowStage): void {
    windowStage.loadContent('pages/FlxMainPage', (_err) => {
      // Initial canvas background aligns with FlxThemeTokens to avoid first-frame flash.
    });
  }

  onContinue(wantParam: Record<string, Object>): AbilityConstant.OnContinueResult {
    wantParam['flxDistributedProfile'] = this.lastDistributedPayload;
    return AbilityConstant.OnContinueResult.AGREE;
  }
}
