// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  FlxMatchedLayer, FlxNodePolicy, FlxNodeStrategy, FlxRuleTestOutcome, FlxUserRule
} from '../model/FlxWave18Models';
import { FlxFallbackRule, FlxRemoteRuleSet, FlxRuleEntry, FlxRuleGroup } from '../model/FlxV1Models';
import { translateHarmony } from '../i18n/FlxHarmonyI18n';

/**
 * HarmonyOS NEXT V1 Rules & Rule DB panel:
 * - Rule Group `.bindMenu(...)` dropdown (switch / create / duplicate / restore default)
 * - Action Filter `.bindMenu(...)` (`全部 | 代理 | 直连 | 拒绝`)
 * - Toggleable Probe Hit bar (`rules.test` attribution)
 * - Expandable rule rows with wrapping address/app chips & inline action pill `.bindMenu(...)` (ZERO blind cycling!)
 * - Pinned `兜底规则` panel with Exit & 3-way Strategy (`速度优先 | 故障转移 | 随机均衡`)
 * - Built-in GeoSite/GeoIP & Remote Rule-Sets footer opening `FlxRuleDbModal`.
 */
@Component
export struct FlxRulesPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link rules: FlxUserRule[];
  @Link ruleGroups: FlxRuleGroup[];
  @Link activeRuleGroupId: string;
  @Link fallbackRule: FlxFallbackRule;
  @Link remoteRuleSets: FlxRemoteRuleSet[];
  @Link policies: Record<string, FlxNodePolicy>;
  @State actionFilter: 'all' | 'proxy' | 'direct' | 'reject' = 'all';
  @State showProbeBar: boolean = false;
  @State probeTarget: string = 'https://gemini.google.com/app';
  @State lastOutcome: FlxRuleTestOutcome | null = null;
  @State expandedRuleId: string = '';
  @State newRuleName: string = '';
  @State newRuleAddr: string = '';
  @State showAddRuleBar: boolean = false;
  onOpenRuleDb: () => void = () => {};
  onTestRule: (target: string) => void = () => {};
  onToast: (msg: string) => void = () => {};

  private t(zh: string, en: string): string {
    return translateHarmony(zh, en, this.locale);
  }

  private activeGroup(): FlxRuleGroup {
    const found = this.ruleGroups.find((g: FlxRuleGroup) => g.id === this.activeRuleGroupId);
    return found ?? this.ruleGroups[0];
  }

  private actionLabel(act: 'all' | 'proxy' | 'direct' | 'reject'): string {
    if (act === 'proxy') return this.t('代理', 'Proxy');
    if (act === 'direct') return this.t('直连', 'Direct');
    if (act === 'reject') return this.t('拒绝', 'Reject');
    return this.t('全部动作', 'All Actions');
  }

  private strategyLabel(s: FlxNodeStrategy): string {
    if (s === 'failover') return this.t('故障转移', 'Failover');
    if (s === 'random') return this.t('随机均衡', 'Load Balance');
    return this.t('速度优先', 'Fastest');
  }

  private filteredRules(): FlxRuleEntry[] {
    const g = this.activeGroup();
    if (!g) return [];
    if (this.actionFilter === 'all') return g.rules;
    return g.rules.filter((r: FlxRuleEntry) => r.action === this.actionFilter);
  }

  private setRuleAction(ruleId: string, nextAction: 'proxy' | 'direct' | 'reject'): void {
    this.ruleGroups = this.ruleGroups.map((g: FlxRuleGroup): FlxRuleGroup => g.id !== this.activeRuleGroupId ? g : {
      id: g.id, name: g.name, kind: g.kind,
      rules: g.rules.map((r: FlxRuleEntry): FlxRuleEntry => r.id === ruleId ? {
        id: r.id, name: r.name, addresses: r.addresses, apps: r.apps,
        action: nextAction, exitTarget: r.exitTarget, strategy: r.strategy, enabled: r.enabled
      } : r)
    });
  }

  private toggleRuleEnabled(ruleId: string, enabled: boolean): void {
    this.ruleGroups = this.ruleGroups.map((g: FlxRuleGroup): FlxRuleGroup => g.id !== this.activeRuleGroupId ? g : {
      id: g.id, name: g.name, kind: g.kind,
      rules: g.rules.map((r: FlxRuleEntry): FlxRuleEntry => r.id === ruleId ? {
        id: r.id, name: r.name, addresses: r.addresses, apps: r.apps,
        action: r.action, exitTarget: r.exitTarget, strategy: r.strategy, enabled: enabled
      } : r)
    });
  }

  private deleteRule(ruleId: string): void {
    this.ruleGroups = this.ruleGroups.map((g: FlxRuleGroup): FlxRuleGroup => g.id !== this.activeRuleGroupId ? g : {
      id: g.id, name: g.name, kind: g.kind,
      rules: g.rules.filter((r: FlxRuleEntry) => r.id !== ruleId)
    });
  }

  private addRuleToActiveGroup(): void {
    const addr = this.newRuleAddr.trim();
    if (addr.length === 0) return;
    const entry: FlxRuleEntry = {
      id: `r-${Date.now()}`,
      name: this.newRuleName.trim() || addr,
      addresses: [addr],
      apps: [],
      action: 'proxy',
      exitTarget: 'auto:fastest',
      strategy: 'fastest',
      enabled: true
    };
    this.ruleGroups = this.ruleGroups.map((g: FlxRuleGroup): FlxRuleGroup => g.id !== this.activeRuleGroupId ? g : {
      id: g.id, name: g.name, kind: g.kind, rules: [...g.rules, entry]
    });
    this.rules = [...this.rules, { id: entry.id, enabled: true, condition: { type: 'domain_suffix', value: addr }, outbound: 'auto:fastest' }];
    this.newRuleName = '';
    this.newRuleAddr = '';
    this.showAddRuleBar = false;
  }

  private runLocalRuleTest(): void {
    this.onTestRule(this.probeTarget);
    const host = this.probeTarget.toLowerCase().replace(/^https?:\/\//, '').split('/')[0];
    let layer: FlxMatchedLayer = 'global_default';
    let matchedId: string | null = null;
    let outbound = this.fallbackRule.action === 'direct' ? 'direct' : 'auto:fastest';

    if (host === 'localhost' || host === '127.0.0.1') {
      layer = 'anti_self_lockout';
      outbound = 'direct';
    } else {
      const g = this.activeGroup();
      for (let i = 0; g && i < g.rules.length; i++) {
        const r = g.rules[i];
        if (!r.enabled) continue;
        if (r.addresses.some((a: string) => host.includes(a.replace('geosite:', '').toLowerCase()))) {
          layer = 'user_rule';
          matchedId = r.id;
          outbound = r.action === 'direct' ? 'direct' : (r.action === 'reject' ? 'reject' : r.exitTarget);
          break;
        }
      }
    }
    this.lastOutcome = {
      inputTarget: this.probeTarget, canonicalHost: host, matchedLayer: layer,
      matchedRuleId: matchedId, resolvedOutbound: outbound, failClosed: false,
      fallbackCandidates: ['auto:fastest', 'direct']
    };
  }

  build() {
    Column({ space: 10 }) {
      // Top bar: Rule Group dropdown + Action filter + Probe toggle + Add Rule
      Row({ space: 6 }) {
        Button(`${this.activeGroup() ? this.activeGroup().name : this.t('默认规则', 'Default Rules')} \u25BE`)
          .height(34).fontSize(12).layoutWeight(1)
          .backgroundColor(this.palette.bgElevated).fontColor(this.palette.textPrimary).borderRadius(8)
          .bindMenu([
            { value: this.t('默认规则', 'Default Rules'), action: () => { this.activeRuleGroupId = 'default'; } },
            { value: `+ ${this.t('新建规则组', 'New Rule Group')}`, action: () => {
              const id = `grp-${this.ruleGroups.length + 1}`;
              this.ruleGroups = [...this.ruleGroups, { id: id, name: `${this.t('自定义规则', 'Custom')} ${this.ruleGroups.length}`, kind: 'custom', rules: [] }];
              this.activeRuleGroupId = id;
            } },
            { value: this.t('复制当前规则组', 'Duplicate Group'), action: () => {
              const src = this.activeGroup();
              const id = `dup-${Date.now()}`;
              this.ruleGroups = [...this.ruleGroups, { id: id, name: `${src.name} (Copy)`, kind: 'custom', rules: [...src.rules] }];
              this.activeRuleGroupId = id;
            } }
          ])
        Button(`${this.actionLabel(this.actionFilter)} \u25BE`)
          .height(34).fontSize(11.5)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textSecondary).borderRadius(8)
          .bindMenu([
            { value: this.t('全部动作', 'All Actions'), action: () => { this.actionFilter = 'all'; } },
            { value: this.t('代理', 'Proxy'), action: () => { this.actionFilter = 'proxy'; } },
            { value: this.t('直连', 'Direct'), action: () => { this.actionFilter = 'direct'; } },
            { value: this.t('拒绝', 'Reject'), action: () => { this.actionFilter = 'reject'; } }
          ])
        Button(this.t('测试', 'Probe')).height(34).fontSize(11.5)
          .backgroundColor(this.showProbeBar ? this.palette.bgSegActive : this.palette.bgSubtle)
          .fontColor(this.palette.textPrimary).borderRadius(8)
          .onClick(() => { this.showProbeBar = !this.showProbeBar; })
        Button('+').width(34).height(34).fontSize(15)
          .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
          .onClick(() => { this.showAddRuleBar = !this.showAddRuleBar; })
      }.width('100%')

      if (this.showProbeBar) {
        Column({ space: 6 }) {
          Row({ space: 6 }) {
            TextInput({ placeholder: this.t('输入域名或 URL 测试命中...', 'Domain or URL to probe...'), text: this.probeTarget })
              .layoutWeight(1).height(36).fontSize(12.5).backgroundColor(this.palette.bgInput).fontColor(this.palette.textPrimary)
              .onChange((val: string) => { this.probeTarget = val; })
            Button(this.t('测试命中', 'Test')).height(36).fontSize(12)
              .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
              .onClick(() => { this.runLocalRuleTest(); })
          }.width('100%')
          if (this.lastOutcome !== null) {
            Text(`${this.lastOutcome.matchedLayer} \u2192 ${this.lastOutcome.resolvedOutbound} (${this.lastOutcome.canonicalHost})`)
              .fontSize(11.5).fontColor(this.palette.statusSuccess)
          }
        }.width('100%').padding(10).backgroundColor(this.palette.bgElevated).borderRadius(9)
      }

      if (this.showAddRuleBar) {
        Row({ space: 6 }) {
          TextInput({ placeholder: this.t('名称', 'Name'), text: this.newRuleName }).layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.bgInput).onChange((v: string) => { this.newRuleName = v; })
          TextInput({ placeholder: 'example.com', text: this.newRuleAddr }).layoutWeight(1).height(34).fontSize(12)
            .backgroundColor(this.palette.bgInput).onChange((v: string) => { this.newRuleAddr = v; })
          Button(this.t('保存', 'Save')).height(34).fontSize(12)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(7)
            .onClick(() => { this.addRuleToActiveGroup(); })
        }.width('100%')
      }

      // Expandable rule rows with inline action pill .bindMenu(...)
      List({ space: 8 }) {
        ForEach(this.filteredRules(), (rule: FlxRuleEntry) => {
          ListItem() {
            Column({ space: 6 }) {
              Row({ space: 8 }) {
                Text(this.expandedRuleId === rule.id ? '\u2304' : '\u203A').fontSize(12).fontColor(this.palette.textSecondary)
                Text(rule.name).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary).layoutWeight(1)
                Button(`${this.actionLabel(rule.action)} \u25BE`).height(26).fontSize(11)
                  .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(999)
                  .bindMenu([
                    { value: this.t('代理', 'Proxy'), action: () => { this.setRuleAction(rule.id, 'proxy'); } },
                    { value: this.t('直连', 'Direct'), action: () => { this.setRuleAction(rule.id, 'direct'); } },
                    { value: this.t('拒绝', 'Reject'), action: () => { this.setRuleAction(rule.id, 'reject'); } }
                  ])
                Toggle({ type: ToggleType.Switch, isOn: rule.enabled })
                  .onChange((on: boolean) => { this.toggleRuleEnabled(rule.id, on); })
              }.width('100%').onClick(() => { this.expandedRuleId = this.expandedRuleId === rule.id ? '' : rule.id; })

              if (this.expandedRuleId === rule.id) {
                Flex({ wrap: FlexWrap.Wrap }) {
                  ForEach(rule.addresses, (addr: string) => {
                    Text(addr).fontSize(11).fontColor(this.palette.textSecondary)
                      .padding({ left: 7, right: 7, top: 3, bottom: 3 }).margin({ right: 6, bottom: 4 })
                      .backgroundColor(this.palette.bgSubtle).borderRadius(6)
                  }, (addr: string) => addr)
                }.width('100%')
                Row() {
                  Blank()
                  Button(this.t('删除规则', 'Delete Rule')).height(26).fontSize(11)
                    .backgroundColor(Color.Transparent).fontColor(this.palette.statusDanger)
                    .onClick(() => { this.deleteRule(rule.id); })
                }.width('100%')
              }
            }
            .width('100%').padding(10).backgroundColor(this.palette.bgElevated)
            .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(9)
          }
        }, (rule: FlxRuleEntry) => rule.id)
      }.width('100%').layoutWeight(1)

      // Pinned Fallback Rule (兜底规则) with Action + Strategy
      Row({ space: 8 }) {
        Column({ space: 2 }) {
          Text(this.t('兜底规则（未命中规则）', 'Fallback (Unmatched)')).fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(`${this.actionLabel(this.fallbackRule.action)} · ${this.strategyLabel(this.fallbackRule.strategy)}`).fontSize(11).fontColor(this.palette.textSecondary)
        }.alignItems(HorizontalAlign.Start).layoutWeight(1)
        Button(`${this.actionLabel(this.fallbackRule.action)} \u25BE`).height(28).fontSize(11)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
          .bindMenu([
            { value: this.t('代理', 'Proxy'), action: () => { this.fallbackRule = { action: 'proxy', exitTarget: this.fallbackRule.exitTarget, strategy: this.fallbackRule.strategy }; } },
            { value: this.t('直连', 'Direct'), action: () => { this.fallbackRule = { action: 'direct', exitTarget: this.fallbackRule.exitTarget, strategy: this.fallbackRule.strategy }; } },
            { value: this.t('拒绝', 'Reject'), action: () => { this.fallbackRule = { action: 'reject', exitTarget: this.fallbackRule.exitTarget, strategy: this.fallbackRule.strategy }; } }
          ])
        Button(`${this.strategyLabel(this.fallbackRule.strategy)} \u25BE`).height(28).fontSize(11)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
          .bindMenu([
            { value: this.t('速度优先', 'Fastest'), action: () => { this.fallbackRule = { action: this.fallbackRule.action, exitTarget: this.fallbackRule.exitTarget, strategy: 'fastest' }; } },
            { value: this.t('故障转移', 'Failover'), action: () => { this.fallbackRule = { action: this.fallbackRule.action, exitTarget: this.fallbackRule.exitTarget, strategy: 'failover' }; } },
            { value: this.t('随机均衡', 'Load Balance'), action: () => { this.fallbackRule = { action: this.fallbackRule.action, exitTarget: this.fallbackRule.exitTarget, strategy: 'random' }; } }
          ])
      }
      .width('100%').padding(11).backgroundColor(this.palette.bgElevated)
      .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)

      // GeoSite / GeoIP + Remote Rule-Sets Footer
      Row() {
        Column({ space: 2 }) {
          Text(this.t('规则库与远程规则集', 'Rule DB & Remote Rule-Sets')).fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(`GeoSite/GeoIP · ${this.remoteRuleSets.length} ${this.t('个远程规则集', 'remote rule-sets')}`).fontSize(11).fontColor(this.palette.textSecondary)
        }.alignItems(HorizontalAlign.Start).layoutWeight(1)
        Text(`${this.t('管理', 'Manage')} \u203A`).fontSize(12).fontColor(this.palette.textSecondary)
      }
      .width('100%').padding(11).backgroundColor(this.palette.bgElevated)
      .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
      .onClick(() => { this.onOpenRuleDb(); })
    }
    .width('100%').height('100%').padding({ start: { value: 16, unit: LengthUnit.VP }, end: { value: 16, unit: LengthUnit.VP }, bottom: 10 })
  }
}
