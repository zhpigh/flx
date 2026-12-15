// SPDX-License-Identifier: Apache-2.0

/**
 * HarmonyOS Watch ArkUI minimalist circular-screen companion aligned with watchOS & Wear OS:
 * - Watch-face dial status badge (Connected/Offline + ISO + RTT)
 * - 1-tap Tunnel Toggle
 * - Pure 2-mode switch (`rule` | `global`)
 * - Pinned `Auto Select (Fastest)` (`auto:fastest`) & quick exit switch
 * - Wrist first-time Mesh pairing confirmation (`同意` / `拒绝` -> `pair.approve`)
 * - Subscription sovereignty wrist decision (`nodes_only` / `full` / `reject`).
 */

type WatchMode = 'rule' | 'global';
type WatchShareDecision = 'nodes_only' | 'full' | 'reject';

interface PendingWristPair {
  peerId: string;
  peerDisplayName: string;
  shortCode: string;
}

@Entry
@Component
struct FlxHarmonyWatchPage {
  @State connected: boolean = true;
  @State mode: WatchMode = 'rule';
  @State selectedOutbound: string = 'auto:fastest';
  @State exitIso: string = 'AUTO';
  @State rttMs: number = 26;
  @State pendingPair: PendingWristPair | null = null;
  @State lastRpc: string = '';

  private dispatchRpc(method: string, params: Record<string, Object>): void {
    this.lastRpc = JSON.stringify({
      jsonrpc: '2.0',
      id: 1,
      method: method,
      params: params
    });
  }

  private decideSubShare(requestId: string, decision: WatchShareDecision): void {
    this.dispatchRpc('sub.share.decide', {
      request_id: requestId,
      decision: decision,
      summary_only_default: true
    });
  }

  build() {
    Scroll() {
      Column({ space: 10 }) {
        // Dial status badge
        Row({ space: 6 }) {
          Text(this.connected ? `${this.exitIso} · ${this.rttMs}ms` : 'Offline')
            .fontSize(14)
            .fontWeight(FontWeight.Medium)
            .fontColor('#F2F4F8')
          Blank()
          Text(this.mode === 'rule' ? '规则' : '全局')
            .fontSize(12)
            .fontColor('#58A6FF')
        }
        .width('100%')
        .padding(8)
        .backgroundColor('#090B0E')
        .borderRadius(10)

        // Wrist first-time pairing approval
        if (this.pendingPair !== null) {
          Column({ space: 6 }) {
            Text(`畅联首次配对 · ${this.pendingPair.peerDisplayName}`)
              .fontSize(12)
              .fontColor('#F59E0B')
            Text(this.pendingPair.shortCode)
              .fontSize(13)
              .fontColor('#F2F4F8')
            Row({ space: 6 }) {
              Button('同意')
                .layoutWeight(1)
                .height(36)
                .backgroundColor('#3FB950')
                .fontColor('#0C1118')
                .onClick(() => {
                  if (this.pendingPair !== null) {
                    this.dispatchRpc('pair.approve', { peer_id: this.pendingPair.peerId, approve: true });
                    this.pendingPair = null;
                  }
                })
              Button('拒绝')
                .layoutWeight(1)
                .height(36)
                .backgroundColor('#E5484D')
                .fontColor('#F2F4F8')
                .onClick(() => {
                  if (this.pendingPair !== null) {
                    this.dispatchRpc('pair.approve', { peer_id: this.pendingPair.peerId, approve: false });
                    this.pendingPair = null;
                  }
                })
            }
          }
          .width('100%')
          .padding(8)
          .backgroundColor('#141820')
          .borderRadius(10)
        }

        // 1-click Tunnel Toggle
        Button(this.connected ? '断开' : '连接')
          .width('100%')
          .height(42)
          .backgroundColor(this.connected ? '#3FB950' : '#58A6FF')
          .fontColor('#0C1118')
          .borderRadius(21)
          .onClick(() => {
            this.connected = !this.connected;
            this.dispatchRpc(this.connected ? 'tunnel.start' : 'tunnel.stop', {});
          })

        // Pure 2-Mode Switch: Rule | Global
        Row({ space: 6 }) {
          ForEach(['rule', 'global'] as WatchMode[], (m: WatchMode) => {
            Button(m === 'rule' ? '规则' : '全局')
              .layoutWeight(1)
              .height(36)
              .backgroundColor(this.mode === m ? '#1E2430' : '#12151B')
              .fontColor(this.mode === m ? '#F2F4F8' : '#8C93A1')
              .borderRadius(18)
              .onClick(() => {
                this.mode = m;
                this.dispatchRpc('mode.set', { mode: m });
              })
          })
        }
        .width('100%')

        // Pinned Auto Select Quick Exit
        Button('自动选择（速度优先）')
          .width('100%')
          .height(36)
          .backgroundColor(this.selectedOutbound === 'auto:fastest' ? '#1E2430' : '#12151B')
          .fontColor('#F2F4F8')
          .borderRadius(18)
          .onClick(() => {
            this.selectedOutbound = 'auto:fastest';
            this.exitIso = 'AUTO';
            this.dispatchRpc('node.select', { outbound: 'auto:fastest' });
          })
      }
      .padding(14)
      .width('100%')
    }
    .width('100%')
    .height('100%')
    .backgroundColor('#000000')
  }
}
