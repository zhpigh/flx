// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  AUTO_FASTEST_OUTBOUND, FlxNodeFilterScope, FlxNodePolicy, FlxNodeSortMode, FlxOutboundNode,
  filterAndSortNodes, resolveAutoFastest
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle, translateHarmony } from '../i18n/FlxHarmonyI18n';
import { FlxCircle, FlxOutboundGroup } from '../model/FlxWave3031Models';
import { FlxSubscriptionItem } from '../model/FlxV1Models';
import { formatLatencyMs } from '../model/FlxWave86L1Models';
import { FlxOutboundGroupsSection } from './FlxWave3031Panels';

/**
 * HarmonyOS NEXT V1 Nodes & Subscriptions panel:
 * - Top bar (`[ + 添加订阅或节点 ]` + `[测速 | 刷新 | ⋯]`)
 * - Unified 3-segment search bar with anchored `.bindMenu(...)` 4-dim Filter & Sort popovers (zero blind cycling)
 * - Expandable subscription cards with snug `[N 节点]` badge, usage hairline, `syncError` + `重试`
 * - Pinned `Auto Select (Fastest)` + swipe/context-menu node actions.
 */
@Component
export struct FlxNodesPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Prop locale: string = 'en';
  @Link selectedOutbound: string;
  @Link nodes: FlxOutboundNode[];
  @Link subscriptions: FlxSubscriptionItem[];
  @Link policies: Record<string, FlxNodePolicy>;
  @Link outboundGroups: FlxOutboundGroup[];
  @Link circles: FlxCircle[];
  @State sortMode: FlxNodeSortMode = 'default';
  @State filterScope: FlxNodeFilterScope = 'all';
  @State query: string = '';
  onOpenAddUniversal: () => void = () => {};
  onOpenScanner: () => void = () => {};
  onSpeedtestAll: () => void = () => {};
  onRefreshSub: (subId: string) => void = () => {};
  onToast: (msg: string) => void = () => {};

  private t(zh: string, en: string): string {
    return translateHarmony(zh, en, this.locale);
  }

  private filterLabel(): string {
    if (this.filterScope === 'reachable') return this.t('仅可用', 'Reachable');
    if (this.filterScope === 'region') return this.t('按地区', 'Region');
    if (this.filterScope === 'protocol') return this.t('按协议', 'Protocol');
    return this.t('全部订阅', 'All Subs');
  }

  private sortLabel(): string {
    if (this.sortMode === 'latency') return this.t('延迟最低', 'Latency');
    if (this.sortMode === 'name') return this.t('名称排序', 'Name');
    if (this.sortMode === 'region') return this.t('地区排序', 'Region');
    return this.t('默认排序', 'Default');
  }

  private fastestSubtitle(): string {
    const fastest = resolveAutoFastest(this.nodes, this.policies);
    return fastest
      ? `${this.t('当前', 'Current')}: ${fastest.name} (${formatLatencyMs(fastest.lastRttMs)})`
      : this.t('探测中...', 'Probing...');
  }

  private visibleNodes(): FlxOutboundNode[] {
    return filterAndSortNodes(this.nodes, this.filterScope, '', this.query, this.sortMode);
  }

  private toggleSubExpand(subId: string): void {
    this.subscriptions = this.subscriptions.map((s: FlxSubscriptionItem): FlxSubscriptionItem =>
      s.id === subId ? {
        id: s.id, name: s.name, url: s.url, nodeNames: s.nodeNames, fetchVia: s.fetchVia,
        userAgent: s.userAgent, usedGb: s.usedGb, totalGb: s.totalGb,
        expiresDays: s.expiresDays, syncError: s.syncError, expanded: !s.expanded
      } : s
    );
  }

  @Builder
  private nodeSwipeActions(nodeName: string) {
    Row({ space: 8 }) {
      Button(this.copy.removeBtn)
        .fontColor(this.palette.accentContrast)
        .backgroundColor(this.palette.statusDanger)
        .onClick(() => {
          this.nodes = this.nodes.filter((n: FlxOutboundNode) => n.name !== nodeName);
          if (this.selectedOutbound === nodeName) {
            this.selectedOutbound = AUTO_FASTEST_OUTBOUND;
          }
        })
    }
  }

  @Builder
  private nodeContextMenu(nodeName: string) {
    Menu() {
      MenuItem({ content: this.t('节点专属规则', 'Node Exclusive Rules') }).onClick(() => {
        if (!this.policies[nodeName]) {
          this.policies[nodeName] = { nodeName: nodeName, modeOverride: 'follow_global', allowOnly: [], directBypass: [] };
        }
        this.onToast(this.t('已配置节点专属策略', 'Node policy updated'));
      })
      MenuItem({ content: this.t('删除节点', 'Remove Node') }).onClick(() => {
        this.nodes = this.nodes.filter((n: FlxOutboundNode) => n.name !== nodeName);
      })
    }
  }

  build() {
    Column({ space: 10 }) {
      // Top action bar: [ + 添加订阅或节点 ] + [测速 | 刷新 | ⋯]
      Row({ space: 8 }) {
        Button(`+ ${this.t('添加订阅或节点', 'Add Sub / Node')}`)
          .height(34).fontSize(12.5).layoutWeight(1)
          .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
          .onClick(() => { this.onOpenAddUniversal(); })
        Button(this.t('测速', 'Test')).height(34).fontSize(12)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
          .onClick(() => { this.onSpeedtestAll(); })
        Button(this.t('刷新', 'Refresh')).height(34).fontSize(12)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
          .onClick(() => {
            if (this.subscriptions.length > 0) { this.onRefreshSub(this.subscriptions[0].id); }
            else { this.onToast(this.t('订阅已刷新', 'Subscriptions refreshed')); }
          })
        Button('\u22EF').width(34).height(34).fontSize(14)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
          .bindMenu([
            { value: this.t('扫一扫导入', 'Scan QR to Import'), action: () => { this.onOpenScanner(); } },
            { value: this.t('全部测速', 'Speedtest All'), action: () => { this.onSpeedtestAll(); } },
            { value: this.t('更新全部订阅', 'Refresh All Subscriptions'), action: () => { this.onToast(this.t('已触发订阅更新', 'Refresh triggered')); } }
          ])
      }.width('100%')

      // Unified 3-segment search bar: [ Filter ▾ | Search... | Sort ▾ ]
      Row({ space: 4 }) {
        Button(`${this.filterLabel()} \u25BE`)
          .height(36).fontSize(11.5).padding({ left: 8, right: 8 })
          .backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
          .bindMenu([
            { value: this.t('全部订阅', 'All Subs'), action: () => { this.filterScope = 'all'; } },
            { value: this.t('仅可用', 'Reachable'), action: () => { this.filterScope = 'reachable'; } },
            { value: this.t('按地区', 'Region'), action: () => { this.filterScope = 'region'; } },
            { value: this.t('按协议', 'Protocol'), action: () => { this.filterScope = 'protocol'; } }
          ])
        TextInput({ placeholder: this.t('搜索订阅或节点...', 'Search subscriptions or nodes...'), text: this.query })
          .layoutWeight(1).height(36).fontSize(13)
          .backgroundColor(Color.Transparent).fontColor(this.palette.textPrimary)
          .onChange((val: string) => { this.query = val; })
        Button(`${this.sortLabel()} \u25BE`)
          .height(36).fontSize(11.5).padding({ left: 8, right: 8 })
          .backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
          .bindMenu([
            { value: this.t('默认排序', 'Default'), action: () => { this.sortMode = 'default'; } },
            { value: this.t('延迟最低', 'Latency'), action: () => { this.sortMode = 'latency'; } },
            { value: this.t('名称排序', 'Name'), action: () => { this.sortMode = 'name'; } },
            { value: this.t('地区排序', 'Region'), action: () => { this.sortMode = 'region'; } }
          ])
      }
      .width('100%').padding({ left: 4, right: 4 })
      .backgroundColor(this.palette.bgElevated)
      .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(9)

      // Expandable subscription cards with snug [N 节点] badge, usage hairline & syncError retry
      ForEach(this.subscriptions, (sub: FlxSubscriptionItem) => {
        Column({ space: 6 }) {
          Row({ space: 6 }) {
            Text(sub.expanded ? '\u2304' : '\u203A').fontSize(13).fontColor(this.palette.textSecondary)
            Text(sub.name).fontSize(13.5).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
            Text(`${sub.nodeNames.length} ${this.t('节点', 'nodes')}`)
              .fontSize(10.5).fontColor(this.palette.textSecondary)
              .padding({ left: 6, right: 6, top: 2, bottom: 2 })
              .backgroundColor(this.palette.bgSubtle).borderRadius(999)
            Blank()
            Text(`${sub.usedGb}/${sub.totalGb} GB`).fontSize(10.5).fontColor(this.palette.textMuted)
            Button('\u22EF').width(26).height(26).fontSize(13).backgroundColor(Color.Transparent).fontColor(this.palette.textSecondary)
              .bindMenu([
                { value: this.t('刷新订阅', 'Refresh'), action: () => { this.onRefreshSub(sub.id); } },
                { value: `${this.t('拉取方式', 'Fetch')}: ${sub.fetchVia} · UA: ${sub.userAgent}`, action: () => { this.onToast(`${sub.fetchVia} / ${sub.userAgent}`); } },
                { value: this.t('删除订阅', 'Delete'), action: () => { this.subscriptions = this.subscriptions.filter((x: FlxSubscriptionItem) => x.id !== sub.id); } }
              ])
          }.width('100%').onClick(() => { this.toggleSubExpand(sub.id); })

          Row() {
            Row().width(`${Math.min(100, Math.round((sub.usedGb / Math.max(1, sub.totalGb)) * 100))}%`).height(2).backgroundColor(this.palette.accent)
          }.width('100%').height(2).backgroundColor(this.palette.bgTrack).borderRadius(1)

          if (sub.syncError.length > 0) {
            Row({ space: 8 }) {
              Text(sub.syncError).fontSize(11).fontColor(this.palette.statusDanger).layoutWeight(1)
              Button(this.t('重试', 'Retry')).height(24).fontSize(11)
                .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(6)
                .onClick(() => { this.onRefreshSub(sub.id); })
            }.width('100%')
          }
        }
        .width('100%').padding(10).backgroundColor(this.palette.bgElevated)
        .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
      }, (sub: FlxSubscriptionItem) => sub.id)

      // Pinned Auto Select (Fastest)
      Row() {
        Column({ space: 3 }) {
          Text(this.copy.autoSelectTitle).fontSize(14).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
          Text(this.fastestSubtitle()).fontSize(11.5).fontColor(this.palette.textSecondary)
        }.alignItems(HorizontalAlign.Start)
        Blank()
        if (this.selectedOutbound === AUTO_FASTEST_OUTBOUND) {
          Text(this.copy.activeTag).fontSize(11.5).fontColor(this.palette.accent)
        }
      }
      .width('100%').padding(12).backgroundColor(this.palette.bgElevated)
      .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
      .onClick(() => { this.selectedOutbound = AUTO_FASTEST_OUTBOUND; })

      FlxOutboundGroupsSection({
        palette: this.palette, copy: this.copy, nodes: this.nodes,
        groups: $outboundGroups, circles: $circles
      })

      List({ space: 8 }) {
        ForEach(this.visibleNodes(), (node: FlxOutboundNode) => {
          ListItem() {
            Row() {
              Text(node.regionIso).fontSize(11.5).fontColor(this.palette.textPrimary)
                .padding({ left: 6, right: 6, top: 3, bottom: 3 })
                .backgroundColor(this.palette.bgSubtle).borderRadius(6)
              Column({ space: 2 }) {
                Text(node.name).fontSize(14).fontColor(this.palette.textPrimary)
                Text(node.protocol).fontSize(11.5).fontColor(this.palette.textSecondary)
              }.margin({ start: { value: 10, unit: LengthUnit.VP } }).alignItems(HorizontalAlign.Start)
              Blank()
              Text(formatLatencyMs(node.lastRttMs)).fontSize(12).fontColor(this.palette.textSecondary)
            }
            .width('100%').padding(12)
            .backgroundColor(this.selectedOutbound === node.name ? this.palette.bgRaised : this.palette.bgElevated)
            .borderWidth(this.palette.hairlinePx).borderColor(this.palette.borderHairline).borderRadius(10)
            .onClick(() => { this.selectedOutbound = node.name; })
            .bindContextMenu(this.nodeContextMenu(node.name), ResponseType.LongPress)
          }
          .swipeAction({ end: this.nodeSwipeActions(node.name) })
        }, (node: FlxOutboundNode) => node.name)
      }.width('100%').layoutWeight(1)
    }
    .width('100%').height('100%').padding({ start: { value: 16, unit: LengthUnit.VP }, end: { value: 16, unit: LengthUnit.VP } })
  }
}
