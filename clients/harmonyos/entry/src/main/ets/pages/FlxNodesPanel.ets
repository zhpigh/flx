// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import {
  AUTO_FASTEST_OUTBOUND,
  FlxNodeFilterScope,
  FlxNodePolicy,
  FlxNodeSortMode,
  FlxOutboundNode,
  filterAndSortNodes,
  resolveAutoFastest
} from '../model/FlxWave18Models';
import { HarmonyCopyBundle } from '../i18n/FlxHarmonyI18n';
import { FlxCircle, FlxOutboundGroup } from '../model/FlxWave3031Models';
import { formatLatencyMs } from '../model/FlxWave86L1Models';
import { FlxOutboundGroupsSection } from './FlxWave3031Panels';

/**
 * HarmonyOS NEXT Nodes panel:
 * - Pinned top `Auto Select (Fastest)` row skipping airport info placeholder nodes
 * - Decoupled sorting (`Sort`) and filtering (`Filter` + search)
 * - Zero bare trash icons: delete/policy actions live inside swipeAction / bindContextMenu / More menu.
 */
@Component
export struct FlxNodesPanel {
  @Prop palette: FlxHarmonyPalette;
  @Prop copy: HarmonyCopyBundle;
  @Link selectedOutbound: string;
  @Link nodes: FlxOutboundNode[];
  @Link policies: Record<string, FlxNodePolicy>;
  @Link outboundGroups: FlxOutboundGroup[];
  @Link circles: FlxCircle[];
  @State sortMode: FlxNodeSortMode = 'default';
  @State filterScope: FlxNodeFilterScope = 'all';
  @State query: string = '';

  @Builder
  private nodeSwipeActions(nodeName: string) {
    Row({ space: 8 }) {
      Button(this.copy.removeBtn)
        .fontColor(this.palette.accentContrast)
        .backgroundColor(this.palette.statusDanger)
        .onClick(() => {
          this.nodes = this.nodes.filter((n) => n.name !== nodeName);
          if (this.selectedOutbound === nodeName) {
            this.selectedOutbound = AUTO_FASTEST_OUTBOUND;
          }
        })
    }
  }

  @Builder
  private nodeContextMenu(nodeName: string) {
    Menu() {
      MenuItem({ content: 'Node Exclusive Rules' }).onClick(() => {
        if (!this.policies[nodeName]) {
          this.policies[nodeName] = { nodeName: nodeName, modeOverride: 'follow_global', allowOnly: [], directBypass: [] };
        }
      })
      MenuItem({ content: 'Remove Node' }).onClick(() => {
        this.nodes = this.nodes.filter((n) => n.name !== nodeName);
      })
    }
  }

  private fastestSubtitle(): string {
    const fastest = resolveAutoFastest(this.nodes, this.policies);
    return fastest ? `Current: ${fastest.name} (${formatLatencyMs(fastest.lastRttMs)})` : 'Probing...';
  }

  private visibleNodes(): FlxOutboundNode[] {
    return filterAndSortNodes(this.nodes, this.filterScope, '', this.query, this.sortMode);
  }

  build() {
    Column({ space: 12 }) {
      TextInput({ placeholder: 'Filter nodes / region / protocol', text: this.query })
        .fontSize(16)
        .backgroundColor(this.palette.bgSubtle)
        .fontColor(this.palette.textPrimary)
        .onChange((val: string) => { this.query = val; })

      Row({ space: 8 }) {
        Button(`Filter: ${this.filterScope}`)
          .layoutWeight(1)
          .height(44)
          .fontSize(12)
          .backgroundColor(this.palette.bgSubtle)
          .fontColor(this.palette.textSecondary)
          .onClick(() => {
            const scopes: FlxNodeFilterScope[] = ['all', 'reachable', 'region', 'protocol'];
            this.filterScope = scopes[(scopes.indexOf(this.filterScope) + 1) % scopes.length];
          })

        Button(`Sort: ${this.sortMode}`)
          .layoutWeight(1)
          .height(44)
          .fontSize(12)
          .backgroundColor(this.palette.bgSubtle)
          .fontColor(this.palette.textSecondary)
          .onClick(() => {
            const sorts: FlxNodeSortMode[] = ['default', 'latency', 'name', 'region'];
            this.sortMode = sorts[(sorts.indexOf(this.sortMode) + 1) % sorts.length];
          })
      }.width('100%')

      // Pinned top Auto Select (Fastest)
      Row() {
        Column({ space: 4 }) {
          Text(this.copy.autoSelectTitle)
            .fontSize(15)
            .fontWeight(FontWeight.Medium)
            .fontColor(this.palette.textPrimary)
          Text(this.fastestSubtitle())
            .fontSize(12)
            .fontColor(this.palette.textSecondary)
        }
        .alignItems(HorizontalAlign.Start)
        Blank()
        if (this.selectedOutbound === AUTO_FASTEST_OUTBOUND) {
          Text(this.copy.activeTag).fontSize(12).fontColor(this.palette.accent)
        }
      }
      .width('100%')
      .padding(12)
      .backgroundColor(this.palette.bgElevated)
      .borderRadius(10)
      .onClick(() => { this.selectedOutbound = AUTO_FASTEST_OUTBOUND; })

      FlxOutboundGroupsSection({
        palette: this.palette,
        copy: this.copy,
        nodes: this.nodes,
        groups: $outboundGroups,
        circles: $circles
      })

      List({ space: 8 }) {
        ForEach(this.visibleNodes(), (node: FlxOutboundNode) => {
          ListItem() {
            Row() {
              Text(node.regionIso)
                .fontSize(12)
                .fontColor(this.palette.textPrimary)
                .padding({ left: 6, right: 6, top: 3, bottom: 3 })
                .backgroundColor(this.palette.bgSubtle)
                .borderRadius(6)
              Column({ space: 2 }) {
                Text(node.name).fontSize(15).fontColor(this.palette.textPrimary)
                Text(node.protocol).fontSize(12).fontColor(this.palette.textSecondary)
              }
              .margin({ left: 10 })
              .alignItems(HorizontalAlign.Start)
              Blank()
              Text(formatLatencyMs(node.lastRttMs))
                .fontSize(12)
                .fontColor(this.palette.textSecondary)
            }
            .width('100%')
            .padding(12)
            .backgroundColor(this.selectedOutbound === node.name ? this.palette.bgRaised : this.palette.bgElevated)
            .borderRadius(10)
            .onClick(() => { this.selectedOutbound = node.name; })
            .bindContextMenu(this.nodeContextMenu(node.name), ResponseType.LongPress)
          }
          .swipeAction({ end: this.nodeSwipeActions(node.name) })
        }, (node: FlxOutboundNode) => node.name)
      }
      .width('100%')
      .layoutWeight(1)
    }
    .width('100%')
    .height('100%')
  }
}
