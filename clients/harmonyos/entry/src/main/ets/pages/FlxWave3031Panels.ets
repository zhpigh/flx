// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import { HarmonyCopyBundle } from '../i18n/FlxHarmonyI18n';
import { FlxOutboundNode } from '../model/FlxWave18Models';
import {
  FlxCircle,
  FlxFeedbackChannel,
  FlxFeedbackKind,
  FlxFeedbackPreview,
  FlxOutboundGroup,
  FlxVpnShareMode,
  buildFeedbackPreview,
  canSubmitFeedback,
  clearCirclesForDeletedGroup,
  cloneCircleWithVpnShare,
  cloneGroupWithPolicy,
  createIsolatedCircle,
  makeSafeSlug,
  resolveVpnShareTargetGroup,
  shouldShowCircleSwitcher
} from '../model/FlxWave3031Models';

/**
 * HarmonyOS NEXT ArkUI progressive-disclosure components for Wave 30 & Wave 31:
 * - Multi-circle hard isolation (single-circle auto-hide + per-circle VPN Share)
 * - Custom outbound groups (multi-select node pool + StrictHold toggle, zero bare trash)
 * - Sovereign 3-route feedback (mandatory sanitized preview + explicit consent gate).
 */

@Component
export struct FlxCirclesSection {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Prop groups: FlxOutboundGroup[] = [];
  @Link circles: FlxCircle[];
  @Link selectedCircleId: string;
  @State showAdvancedNew: boolean = false;
  @State newCircleName: string = '';

  private nextVpnShareMode(cur: FlxVpnShareMode): FlxVpnShareMode {
    if (cur === 'disabled') return 'exit_only';
    if (cur === 'exit_only') return 'full_sub_sync';
    return 'disabled';
  }

  private activeCircle(): FlxCircle {
    return this.circles.find((c) => c.circleId === this.selectedCircleId) ?? this.circles[0];
  }

  private cycleActiveVpnShare(): void {
    const active = this.activeCircle();
    const nextMode = this.nextVpnShareMode(active.vpnShareMode);
    if (nextMode === 'disabled') {
      this.circles = this.circles.map((c) =>
        c.circleId === active.circleId ? cloneCircleWithVpnShare(c, 'disabled', '') : c
      );
      return;
    }
    const targetGid = resolveVpnShareTargetGroup(this.groups, active.vpnShareTargetGroupId);
    if (targetGid === null) {
      return;
    }
    this.circles = this.circles.map((c) =>
      c.circleId === active.circleId ? cloneCircleWithVpnShare(c, nextMode, targetGid) : c
    );
  }

  build() {
    Column({ space: 10 }) {
      Row() {
        Text(this.copy.circleTitle).fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Text(`${this.activeCircle().subnetCidr} · ${this.activeCircle().dnsSuffix}`).fontSize(11).fontColor(this.palette.textSecondary)
      }.width('100%')

      // Progressive disclosure: hide circle switcher when only 1 circle exists
      if (shouldShowCircleSwitcher(this.circles)) {
        Row({ space: 8 }) {
          ForEach(this.circles, (c: FlxCircle) => {
            Button(c.displayName)
              .height(40)
              .fontColor(c.circleId === this.activeCircle().circleId ? this.palette.accentContrast : this.palette.textSecondary)
              .backgroundColor(c.circleId === this.activeCircle().circleId ? this.palette.accent : this.palette.bgRaised)
              .onClick(() => { this.selectedCircleId = c.circleId; })
          }, (c: FlxCircle) => c.circleId)
        }
      }

      Row() {
        Text(`${this.copy.vpnShareLabel} (${this.activeCircle().displayName})`).fontSize(13).fontColor(this.palette.textSecondary)
        Blank()
        Button(this.activeCircle().vpnShareMode)
          .height(40)
          .fontColor(this.palette.textPrimary)
          .backgroundColor(this.palette.bgRaised)
          .onClick(() => { this.cycleActiveVpnShare(); })
      }.width('100%')

      Button(this.copy.newCircleLabel)
        .height(36)
        .backgroundColor(Color.Transparent)
        .fontColor(this.palette.textSecondary)
        .onClick(() => { this.showAdvancedNew = !this.showAdvancedNew; })

      if (this.showAdvancedNew) {
        TextInput({ placeholder: 'Family / Studio', text: this.newCircleName })
          .fontSize(16)
          .backgroundColor(this.palette.bgElevated)
          .fontColor(this.palette.textPrimary)
          .onChange((v: string) => { this.newCircleName = v; })
        Button(this.copy.createBtn)
          .width('100%')
          .height(44)
          .backgroundColor(this.palette.accent)
          .fontColor(this.palette.accentContrast)
          .onClick(() => {
            const label = this.newCircleName.trim() || `Circle ${this.circles.length + 1}`;
            const existing = new Set<string>(this.circles.map((c) => c.circleId));
            const slug = makeSafeSlug(label, 'circle', existing);
            const created = createIsolatedCircle(slug, label, this.circles.length + 1);
            this.circles = [...this.circles, created];
            this.selectedCircleId = created.circleId;
            this.newCircleName = '';
            this.showAdvancedNew = false;
          })
      }
    }
    .width('100%')
    .padding(14)
    .backgroundColor(this.palette.bgSubtle)
    .borderRadius(12)
    .alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxOutboundGroupsSection {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Prop nodes: FlxOutboundNode[];
  @Link groups: FlxOutboundGroup[];
  @Link circles: FlxCircle[];
  @State showBuilder: boolean = false;
  @State draftName: string = '';
  @State draftNodes: string[] = [];
  @State draftStrictHold: boolean = true;

  private removeGroup(groupId: string): void {
    this.groups = this.groups.filter((item) => item.groupId !== groupId);
    this.circles = clearCirclesForDeletedGroup(this.circles, groupId);
  }

  build() {
    Column({ space: 8 }) {
      Row() {
        Text(this.copy.groupsTitle).fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button(this.showBuilder ? '-' : '+')
          .height(36)
          .backgroundColor(this.palette.bgRaised)
          .fontColor(this.palette.textPrimary)
          .onClick(() => { this.showBuilder = !this.showBuilder; })
      }.width('100%')

      ForEach(this.groups, (g: FlxOutboundGroup) => {
        Row({ space: 8 }) {
          Column({ space: 2 }) {
            Text(`${g.name} (${g.nodeIds.length})`).fontSize(14).fontColor(this.palette.textPrimary)
            Text(`${g.strategy} · ${g.outagePolicy}`).fontSize(11).fontColor(this.palette.textSecondary)
          }.alignItems(HorizontalAlign.Start)
          Blank()
          Button(g.outagePolicy === 'strict_hold' ? 'HOLD' : 'FALL').height(36).onClick(() => {
            this.groups = this.groups.map((item) =>
              item.groupId === g.groupId
                ? cloneGroupWithPolicy(
                  item,
                  item.enabled,
                  item.outagePolicy === 'strict_hold' ? 'fallback_default' : 'strict_hold'
                )
                : item
            );
          })
          Button(g.enabled ? this.copy.onLabel : this.copy.offLabel).height(36).onClick(() => {
            this.groups = this.groups.map((item) =>
              item.groupId === g.groupId ? cloneGroupWithPolicy(item, !item.enabled, item.outagePolicy) : item
            );
          })
          Button(this.copy.removeBtn).height(36).onClick(() => {
            this.removeGroup(g.groupId);
          })
        }.width('100%').padding(8).backgroundColor(this.palette.bgElevated).borderRadius(8)
      }, (g: FlxOutboundGroup) => g.groupId)

      if (this.showBuilder) {
        TextInput({ placeholder: 'AI Pool', text: this.draftName })
          .fontSize(16)
          .backgroundColor(this.palette.bgElevated)
          .fontColor(this.palette.textPrimary)
          .onChange((v: string) => { this.draftName = v; })
        ForEach(this.nodes, (n: FlxOutboundNode) => {
          Button(`${this.draftNodes.includes(n.name) ? '[x]' : '[ ]'} ${n.name}`)
            .height(36)
            .backgroundColor(this.palette.bgElevated)
            .fontColor(this.palette.textPrimary)
            .onClick(() => {
              this.draftNodes = this.draftNodes.includes(n.name)
                ? this.draftNodes.filter((id) => id !== n.name)
                : [...this.draftNodes, n.name];
            })
        }, (n: FlxOutboundNode) => n.name)
        Button(`${this.draftStrictHold ? '[x]' : '[ ]'} ${this.copy.strictHoldLabel}`)
          .height(40)
          .backgroundColor(Color.Transparent)
          .fontColor(this.palette.textPrimary)
          .onClick(() => { this.draftStrictHold = !this.draftStrictHold; })
        Button(this.copy.saveGroupBtn)
          .width('100%')
          .height(44)
          .backgroundColor(this.palette.accent)
          .fontColor(this.palette.accentContrast)
          .onClick(() => {
            if (this.draftNodes.length === 0) return;
            const name = this.draftName.trim() || `Pool ${this.groups.length + 1}`;
            const existingIds = new Set<string>(this.groups.map((g) => g.groupId));
            this.groups = [...this.groups, {
              groupId: makeSafeSlug(name, 'grp', existingIds),
              name: name,
              kind: 'named',
              enabled: true,
              nodeIds: [...this.draftNodes],
              strategy: 'fastest',
              outagePolicy: this.draftStrictHold ? 'strict_hold' : 'fallback_default',
              bindings: []
            }];
            this.draftName = '';
            this.draftNodes = [];
            this.showBuilder = false;
          })
      }
    }
    .width('100%')
    .padding(12)
    .backgroundColor(this.palette.bgSubtle)
    .borderRadius(10)
    .alignItems(HorizontalAlign.Start)
  }
}

@Component
export struct FlxFeedbackSection {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Prop locale: string;
  @Prop knownHosts: string[];
  @State expanded: boolean = false;
  @State kind: FlxFeedbackKind = 'bug';
  @State summary: string = '';
  @State preview: FlxFeedbackPreview | null = null;
  @State userConsented: boolean = false;
  @State statusNote: string = '';

  private trySubmit(channel: FlxFeedbackChannel): void {
    if (!canSubmitFeedback(this.userConsented, channel, this.preview)) {
      this.statusNote = 'UNAUTHORIZED:ConsentRequired';
      return;
    }
    this.statusNote = `READY ${channel} (${this.preview?.id ?? ''})`;
  }

  build() {
    Column({ space: 10 }) {
      Row() {
        Text(this.copy.feedbackTitle).fontSize(15).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button(this.expanded ? '-' : '+').height(36).onClick(() => { this.expanded = !this.expanded; })
      }.width('100%')
      Text(this.copy.feedbackSubtitle).fontSize(12).fontColor(this.palette.textSecondary)

      if (this.expanded) {
        TextInput({ placeholder: 'Summary...', text: this.summary })
          .fontSize(16)
          .backgroundColor(this.palette.bgElevated)
          .fontColor(this.palette.textPrimary)
          .onChange((v: string) => {
            if (v !== this.summary) {
              this.summary = v;
              this.preview = null;
              this.userConsented = false;
            }
          })
        Button(this.copy.feedbackPreviewBtn)
          .width('100%')
          .height(44)
          .backgroundColor(this.palette.bgRaised)
          .fontColor(this.palette.textPrimary)
          .onClick(() => {
            this.userConsented = false;
            this.preview = buildFeedbackPreview(this.kind, this.summary, this.locale, this.knownHosts);
            this.statusNote = this.preview
              ? (this.preview.redaction.verified ? `VERIFIED (${this.preview.id})` : 'REDACTION_VERIFICATION_FAILED')
              : 'EmptySummary';
          })

        if (this.preview !== null) {
          Text(this.preview.jsonPlaintext).fontSize(11).fontColor(this.palette.textSecondary)
          Button(`${this.userConsented ? '[x]' : '[ ]'} ${this.copy.feedbackConsentLabel}`)
            .height(40)
            .backgroundColor(Color.Transparent)
            .fontColor(this.palette.textPrimary)
            .onClick(() => { this.userConsented = !this.userConsented; })
          Button(this.copy.feedbackRouteRelay).width('100%').height(44).enabled(this.userConsented && this.preview.redaction.verified)
            .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
            .onClick(() => { this.trySubmit('anonymous-relay'); })
          Button(this.copy.feedbackRouteGithub).width('100%').height(44).enabled(this.userConsented && this.preview.redaction.verified)
            .backgroundColor(this.palette.bgRaised).fontColor(this.palette.textPrimary)
            .onClick(() => { this.trySubmit('github-url'); })
          Button(this.copy.feedbackRouteMail).width('100%').height(44).enabled(this.userConsented && this.preview.redaction.verified)
            .backgroundColor(this.palette.bgRaised).fontColor(this.palette.textPrimary)
            .onClick(() => { this.trySubmit('mailto'); })
        }
        if (this.statusNote.length > 0) {
          Text(this.statusNote).fontSize(12).fontColor(this.palette.textSecondary)
        }
      }
    }
    .width('100%')
    .padding(12)
    .backgroundColor(this.palette.bgSubtle)
    .borderRadius(10)
    .alignItems(HorizontalAlign.Start)
  }
}
