// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FlxMatchedLayer,
  FlxNodePolicy,
  FlxRuleConditionType,
  FlxRuleTestOutcome,
  FlxUserRule
} from '../model/FlxWave18Models';

/**
 * HarmonyOS NEXT Four-Layer Flexible Rules & Per-Node Policy panel
 * (`rules.list` / `rules.set` / `rules.test` with 6 condition types including
 * `api_endpoint` & `process_and_target`, per-node `allow_only` / `direct_bypass`,
 * and transparent `matched_layer` attribution).
 */
@Component
export struct FlxRulesPanel {
  @Prop palette: FlxHarmonyPalette;
  @Link rules: FlxUserRule[];
  @Link policies: Record<string, FlxNodePolicy>;
  @State probeTarget: string = 'https://gemini.google.com/app';
  @State probeApp: string = 'Browser';
  @State lastOutcome: FlxRuleTestOutcome | null = null;
  @State newConditionType: FlxRuleConditionType = 'api_endpoint';
  @State newConditionValue: string = 'api.example.com';

  private runLocalRuleTest(): void {
    const host = this.probeTarget.toLowerCase().replace(/^https?:\/\//, '').split('/')[0];
    let layer: FlxMatchedLayer = 'global_default';
    let matchedId: string | null = null;
    let outbound = 'auto:fastest';

    if (host === 'localhost' || host === '127.0.0.1') {
      layer = 'anti_self_lockout';
      outbound = 'direct';
    } else {
      const policyKeys = Object.keys(this.policies);
      for (let i = 0; i < policyKeys.length; i++) {
        const pol = this.policies[policyKeys[i]];
        if (pol.directBypass.some((c) => host.endsWith(c.value.toLowerCase()))) {
          layer = 'node_policy';
          matchedId = 'direct_bypass';
          outbound = 'direct';
          break;
        }
        if (pol.allowOnly.length > 0 && pol.allowOnly.some((c) => host.endsWith((c.host ?? c.value).toLowerCase()))) {
          layer = 'node_policy';
          matchedId = 'allow_only';
          outbound = pol.nodeName;
          break;
        }
      }
      if (layer === 'global_default') {
        for (let i = 0; i < this.rules.length; i++) {
          const r = this.rules[i];
          if (!r.enabled) continue;
          if ((r.condition.type === 'service_pack' && r.condition.value === 'gemini' && host.includes('gemini.google.com'))
            || host.endsWith(r.condition.value.toLowerCase())) {
            layer = 'user_rule';
            matchedId = r.id;
            outbound = r.outbound;
            break;
          }
        }
      }
    }

    this.lastOutcome = {
      inputTarget: this.probeTarget,
      canonicalHost: host,
      matchedLayer: layer,
      matchedRuleId: matchedId,
      resolvedOutbound: outbound,
      failClosed: false,
      fallbackCandidates: ['auto:fastest', 'direct']
    };
  }

  build() {
    Column({ space: 14 }) {
      Text('Four-Layer Rules (rules.list / rules.set / rules.test)')
        .fontSize(16)
        .fontWeight(FontWeight.Medium)
        .fontColor(this.palette.textPrimary)

      TextInput({ placeholder: 'Target URL or host', text: this.probeTarget })
        .fontSize(16)
        .backgroundColor(this.palette.bgSubtle)
        .fontColor(this.palette.textPrimary)
        .onChange((val: string) => { this.probeTarget = val; })

      Button('Test Four-Layer Attribution')
        .width('100%')
        .height(48)
        .backgroundColor(this.palette.accent)
        .fontColor(this.palette.accentContrast)
        .onClick(() => { this.runLocalRuleTest(); })

      if (this.lastOutcome !== null) {
        Column({ space: 4 }) {
          Text(`matched_layer: ${this.lastOutcome.matchedLayer}`)
            .fontSize(13)
            .fontColor(this.palette.accent)
          Text(`resolved_outbound: ${this.lastOutcome.resolvedOutbound} (${this.lastOutcome.canonicalHost})`)
            .fontSize(13)
            .fontColor(this.palette.textSecondary)
        }
        .width('100%')
        .padding(12)
        .backgroundColor(this.palette.bgSubtle)
        .borderRadius(10)
        .alignItems(HorizontalAlign.Start)
      }

      Row({ space: 8 }) {
        Button(`Type: ${this.newConditionType}`)
          .layoutWeight(1)
          .height(44)
          .fontSize(12)
          .backgroundColor(this.palette.bgSubtle)
          .fontColor(this.palette.textSecondary)
          .onClick(() => {
            const types: FlxRuleConditionType[] = [
              'service_pack', 'app_process', 'domain_suffix', 'ip_cidr', 'api_endpoint', 'process_and_target'
            ];
            this.newConditionType = types[(types.indexOf(this.newConditionType) + 1) % types.length];
          })

        Button('Add Rule')
          .height(44)
          .fontSize(12)
          .backgroundColor(this.palette.bgRaised)
          .fontColor(this.palette.textPrimary)
          .onClick(() => {
            this.rules = [
              ...this.rules,
              {
                id: `rule-${this.rules.length + 1}`,
                enabled: true,
                condition: {
                  type: this.newConditionType,
                  value: this.newConditionValue,
                  host: this.newConditionType === 'api_endpoint' ? this.newConditionValue : undefined,
                  process: this.newConditionType === 'process_and_target' ? this.probeApp : undefined,
                  targetHost: this.newConditionType === 'process_and_target' ? this.newConditionValue : undefined
                },
                outbound: 'auto:fastest'
              }
            ];
          })
      }.width('100%')

      List({ space: 8 }) {
        ForEach(this.rules, (rule: FlxUserRule) => {
          ListItem() {
            Row() {
              Column({ space: 2 }) {
                Text(`${rule.condition.type}: ${rule.condition.value}`)
                  .fontSize(14)
                  .fontColor(this.palette.textPrimary)
                Text(`-> ${rule.outbound}`)
                  .fontSize(12)
                  .fontColor(this.palette.textSecondary)
              }
              .alignItems(HorizontalAlign.Start)
              Blank()
            }
            .width('100%')
            .padding(10)
            .backgroundColor(this.palette.bgSubtle)
            .borderRadius(8)
          }
        }, (rule: FlxUserRule) => rule.id)
      }
      .width('100%')
      .layoutWeight(1)
    }
    .width('100%')
    .height('100%')
    .alignItems(HorizontalAlign.Start)
  }
}
