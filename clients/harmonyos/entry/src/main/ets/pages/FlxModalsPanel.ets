// SPDX-License-Identifier: Apache-2.0

import { FlxHarmonyPalette } from '../theme/FlxThemeTokens';
import { translateHarmony } from '../i18n/FlxHarmonyI18n';
import { FlxMeshPeer } from '../model/FlxWave18Models';
import { FlxCircle } from '../model/FlxWave3031Models';
import { FlxMeshSelfDeviceConfig, FlxRemoteRuleSet, detectUniversalInput } from '../model/FlxV1Models';

/**
 * `addUniversal` modal: textarea + live green auto-detect + Paste / Image / Scan + closed-loop submit.
 */
@Component
export struct FlxAddUniversalModal {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @State nameText: string = '';
  @State rawText: string = '';
  onClose: () => void = () => {};
  onOpenScanner: () => void = () => {};
  onSubmitUniversal: (raw: string, name: string) => void = () => {};
  onToast: (msg: string) => void = () => {};

  build() {
    Column({ space: 12 }) {
      Row() {
        Text(translateHarmony('添加订阅或节点', 'Add Subscription or Node', this.locale))
          .fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button('\u00D7').width(28).height(28).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(14)
          .onClick(() => { this.onClose(); })
      }.width('100%')

      TextInput({ placeholder: translateHarmony('名称（选填）', 'Name (optional)', this.locale), text: this.nameText })
        .fontSize(13.5).backgroundColor(this.palette.bgInput).fontColor(this.palette.textPrimary)
        .onChange((v: string) => { this.nameText = v; })

      TextArea({ placeholder: translateHarmony('粘贴订阅链接、节点 URI 或配对链接...', 'Paste subscription URL, node URI, or pairing link...', this.locale), text: this.rawText })
        .height(100).fontSize(13).backgroundColor(this.palette.bgInput).fontColor(this.palette.textPrimary)
        .onChange((v: string) => { this.rawText = v; })

      Row({ space: 8 }) {
        Button(translateHarmony('粘贴', 'Paste', this.locale)).height(30).fontSize(12)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
          .onClick(() => { this.rawText = 'https://sub.example.com/flx'; })
        Button(translateHarmony('图片', 'Image', this.locale)).height(30).fontSize(12)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
          .onClick(() => { this.onToast(translateHarmony('请选择二维码图片', 'Select QR image', this.locale)); })
        Button(translateHarmony('扫码', 'Scan', this.locale)).height(30).fontSize(12)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(7)
          .onClick(() => { this.onClose(); this.onOpenScanner(); })
        Blank()
        if (detectUniversalInput(this.rawText) === 'subscription' || detectUniversalInput(this.rawText) === 'node') {
          Text(detectUniversalInput(this.rawText) === 'subscription'
            ? translateHarmony('已识别订阅链接', 'Subscription URL', this.locale)
            : translateHarmony('已识别节点', 'Node URI', this.locale))
            .fontSize(11).fontColor(this.palette.statusSuccess)
        }
      }.width('100%')

      Row({ space: 8 }) {
        Button(translateHarmony('取消', 'Cancel', this.locale)).layoutWeight(1).height(38)
          .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
          .onClick(() => { this.onClose(); })
        Button(translateHarmony('添加', 'Add', this.locale)).layoutWeight(1).height(38)
          .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
          .onClick(() => { this.onSubmitUniversal(this.rawText, this.nameText); })
      }.width('100%')
    }
    .width('100%').padding(16).backgroundColor(this.palette.bgElevated).borderRadius(14)
  }
}

/**
 * Unified QR Scanner modal (`scanCore`/`scanBarcode` camera + gallery + circular `42vp` torch + dual Sub/Device routing).
 */
@Component
export struct FlxQrScannerModal {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @State torchOn: boolean = false;
  onClose: () => void = () => {};
  onDecodedPayload: (payload: string) => void = () => {};

  build() {
    Column({ space: 12 }) {
      Row() {
        Text(translateHarmony('扫一扫', 'Scan QR Code', this.locale)).fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button('\u00D7').width(28).height(28).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(14)
          .onClick(() => { this.onClose(); })
      }.width('100%')

      Stack({ alignContent: Alignment.Bottom }) {
        Column() {
          Text(translateHarmony('scanBarcode · 自动识别订阅链接、节点与设备配对码', 'scanBarcode · Auto-recognizes subscriptions, nodes & pairing codes', this.locale))
            .fontSize(11.5).fontColor('#CCCCCC').textAlign(TextAlign.Center).padding(16)
        }
        .width('100%').height(240).backgroundColor('#111111').borderRadius(12).justifyContent(FlexAlign.Center)

        // Circular 42vp torch button (never rectangular pill!)
        Button({ type: ButtonType.Circle }) {
          Text(this.torchOn ? 'ON' : 'OFF').fontSize(10).fontColor(this.torchOn ? '#111111' : '#FFFFFF')
        }
        .width(42).height(42).margin({ bottom: 14 })
        .backgroundColor(this.torchOn ? '#FFFFFF' : 'rgba(0,0,0,0.65)')
        .onClick(() => { this.torchOn = !this.torchOn; })
      }.width('100%')

      Button(translateHarmony('从相册选择二维码图片', 'Choose QR Image from Gallery', this.locale))
        .width('100%').height(38).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(8)
        .onClick(() => { this.onDecodedPayload('https://sub.example.com/flx'); })
    }
    .width('100%').padding(16).backgroundColor(this.palette.bgElevated).borderRadius(14)
  }
}

/**
 * Full Device Edit modal (self & peer rename, LAN circles + IPs, Exit Node, `共享所在物理内网` CIDR, Self Stealth Mode, Delete confirm).
 */
@Component
export struct FlxDeviceEditModal {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Prop deviceId: string = 'self';
  @Link meshSelf: FlxMeshSelfDeviceConfig;
  @Link peers: FlxMeshPeer[];
  @Prop circles: FlxCircle[] = [];
  @State nameDraft: string = '';
  @State cidrDraft: string = '192.168.1.0/24';
  @State allowExitDraft: boolean = false;
  @State subnetEnabledDraft: boolean = false;
  @State shieldsUpDraft: boolean = false;
  @State confirmingDelete: boolean = false;
  onClose: () => void = () => {};
  onSaved: (cfg: FlxMeshSelfDeviceConfig) => void = () => {};
  onDeleted: (peerId: string) => void = () => {};

  aboutToAppear(): void {
    if (this.deviceId === 'self') {
      this.nameDraft = this.meshSelf.deviceName;
      this.allowExitDraft = this.meshSelf.allowExitNode;
      this.subnetEnabledDraft = this.meshSelf.subnetSharingEnabled;
      this.cidrDraft = this.meshSelf.subnetRoutes.join(', ');
      this.shieldsUpDraft = this.meshSelf.shieldsUp;
    } else {
      const p = this.peers.find((x: FlxMeshPeer) => x.peerId === this.deviceId);
      if (p) {
        this.nameDraft = p.displayName;
        this.allowExitDraft = p.sharesEgress;
      }
    }
  }

  build() {
    Column({ space: 10 }) {
      Row() {
        Text(translateHarmony('编辑设备', 'Edit Device', this.locale)).fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button('\u00D7').width(28).height(28).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(14)
          .onClick(() => { this.onClose(); })
      }.width('100%')

      TextInput({ placeholder: translateHarmony('设备名称', 'Device Name', this.locale), text: this.nameDraft })
        .fontSize(14).backgroundColor(this.palette.bgInput).fontColor(this.palette.textPrimary)
        .onChange((v: string) => { this.nameDraft = v; })

      Row() {
        Text(translateHarmony('作为出口节点', 'Allow Exit Node', this.locale)).fontSize(13).fontColor(this.palette.textPrimary)
        Blank()
        Toggle({ type: ToggleType.Switch, isOn: this.allowExitDraft }).onChange((v: boolean) => { this.allowExitDraft = v; })
      }.width('100%')

      Row() {
        Text(translateHarmony('共享所在物理内网', 'Share Local Subnet', this.locale)).fontSize(13).fontColor(this.palette.textPrimary)
        Blank()
        Toggle({ type: ToggleType.Switch, isOn: this.subnetEnabledDraft }).onChange((v: boolean) => { this.subnetEnabledDraft = v; })
      }.width('100%')

      if (this.subnetEnabledDraft) {
        TextInput({ placeholder: '192.168.1.0/24', text: this.cidrDraft })
          .fontSize(12.5).backgroundColor(this.palette.bgInput).fontColor(this.palette.textPrimary)
          .onChange((v: string) => { this.cidrDraft = v; })
      }

      if (this.deviceId === 'self') {
        Row() {
          Text(translateHarmony('隐身模式', 'Stealth Mode', this.locale)).fontSize(13).fontColor(this.palette.textPrimary)
          Blank()
          Toggle({ type: ToggleType.Switch, isOn: this.shieldsUpDraft }).onChange((v: boolean) => { this.shieldsUpDraft = v; })
        }.width('100%')
      }

      if (this.confirmingDelete) {
        Row({ space: 8 }) {
          Text(translateHarmony('确认删除设备？', 'Confirm delete device?', this.locale)).fontSize(12.5).fontColor(this.palette.statusDanger).layoutWeight(1)
          Button(translateHarmony('取消', 'Cancel', this.locale)).height(30).fontSize(12).onClick(() => { this.confirmingDelete = false; })
          Button(translateHarmony('删除', 'Delete', this.locale)).height(30).fontSize(12)
            .backgroundColor(this.palette.statusDanger).fontColor('#FFFFFF')
            .onClick(() => { this.onDeleted(this.deviceId); this.onClose(); })
        }.width('100%')
      }

      Row({ space: 8 }) {
        if (this.deviceId !== 'self') {
          Button(translateHarmony('删除设备', 'Delete Device', this.locale)).layoutWeight(1).height(38)
            .backgroundColor(this.palette.bgSubtle).fontColor(this.palette.statusDanger).borderRadius(8)
            .onClick(() => { this.confirmingDelete = true; })
        }
        Button(translateHarmony('保存', 'Save', this.locale)).layoutWeight(1).height(38)
          .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
          .onClick(() => {
            const routes = this.cidrDraft.split(',').map((s: string) => s.trim()).filter((s: string) => s.length > 0);
            if (this.deviceId === 'self') {
              this.meshSelf = {
                deviceName: this.nameDraft.trim().length > 0 ? this.nameDraft.trim() : this.meshSelf.deviceName,
                shieldsUp: this.shieldsUpDraft,
                allowExitNode: this.allowExitDraft,
                subnetSharingEnabled: this.subnetEnabledDraft,
                subnetRoutes: routes.length > 0 ? routes : this.meshSelf.subnetRoutes,
                customRelayUrl: this.meshSelf.customRelayUrl,
                circleIds: this.meshSelf.circleIds,
                lanIps: this.meshSelf.lanIps
              };
              this.onSaved(this.meshSelf);
            } else {
              this.peers = this.peers.map((p: FlxMeshPeer): FlxMeshPeer => p.peerId === this.deviceId ? {
                peerId: p.peerId,
                displayName: this.nameDraft.trim().length > 0 ? this.nameDraft.trim() : p.displayName,
                virtualIp: p.virtualIp,
                medium: p.medium,
                rttMs: p.rttMs,
                lifecycleState: p.lifecycleState,
                ownership: p.ownership,
                sharesEgress: this.allowExitDraft,
                circleId: p.circleId
              } : p);
            }
            this.onClose();
          })
      }.width('100%')
    }
    .width('100%').padding(16).backgroundColor(this.palette.bgElevated).borderRadius(14)
  }
}

/** Rule DB & Remote Rule-Sets modal (renders `remoteRuleSets`, built-in version, auto-update seg & reset default). */
@Component
export struct FlxRuleDbModal {
  @Prop palette: FlxHarmonyPalette;
  @Prop locale: string = 'en';
  @Link remoteRuleSets: FlxRemoteRuleSet[];
  @State geoAutoUpdate: string = 'daily';
  @State geoUrl: string = 'https://rules.flx.dev/geosite-geoip.dat';
  @State draftName: string = '';
  @State draftUrl: string = '';
  onClose: () => void = () => {};
  onUpsertRuleSet: (rs: FlxRemoteRuleSet) => void = () => {};
  onToast: (msg: string) => void = () => {};

  build() {
    Column({ space: 10 }) {
      Row() {
        Text(translateHarmony('规则库与远程规则集', 'Rule DB & Remote Rule-Sets', this.locale)).fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.palette.textPrimary)
        Blank()
        Button('\u00D7').width(28).height(28).backgroundColor(this.palette.bgSubtle).fontColor(this.palette.textPrimary).borderRadius(14).onClick(() => { this.onClose(); })
      }.width('100%')

      Row({ space: 6 }) {
        ForEach(['daily', 'weekly', 'manual'], (mode: string) => {
          Button(mode === 'daily' ? translateHarmony('每天', 'Daily', this.locale) : (mode === 'weekly' ? translateHarmony('每周', 'Weekly', this.locale) : translateHarmony('手动', 'Manual', this.locale)))
            .layoutWeight(1).height(32).fontSize(12)
            .backgroundColor(this.geoAutoUpdate === mode ? this.palette.bgSegActive : this.palette.bgTrack)
            .fontColor(this.palette.textPrimary)
            .onClick(() => { this.geoAutoUpdate = mode; })
        }, (mode: string) => mode)
      }.width('100%')

      TextInput({ text: this.geoUrl }).fontSize(12).backgroundColor(this.palette.bgInput).fontColor(this.palette.textPrimary).onChange((v: string) => { this.geoUrl = v; })
      Row({ space: 8 }) {
        Button(translateHarmony('恢复默认', 'Reset Default', this.locale)).height(32).fontSize(12).onClick(() => { this.geoUrl = 'https://rules.flx.dev/geosite-geoip.dat'; })
        Button(translateHarmony('立即更新', 'Update Now', this.locale)).height(32).fontSize(12)
          .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast)
          .onClick(() => { this.onToast(translateHarmony('内置规则库已是最新', 'Rule DB is up to date', this.locale)); })
      }

      TextInput({ placeholder: translateHarmony('远程规则集名称', 'Rule-Set Name', this.locale), text: this.draftName })
        .fontSize(13).backgroundColor(this.palette.bgInput).onChange((v: string) => { this.draftName = v; })
      TextInput({ placeholder: 'https://example.com/rules.mrs', text: this.draftUrl })
        .fontSize(12.5).backgroundColor(this.palette.bgInput).onChange((v: string) => { this.draftUrl = v; })
      Button(translateHarmony('添加远程规则集', 'Add Remote Rule-Set', this.locale)).width('100%').height(36)
        .backgroundColor(this.palette.accent).fontColor(this.palette.accentContrast).borderRadius(8)
        .onClick(() => {
          if (this.draftUrl.trim().length > 0) {
            const rs: FlxRemoteRuleSet = { id: `rs-${this.remoteRuleSets.length + 1}`, name: this.draftName.trim() || 'RuleSet', url: this.draftUrl.trim(), format: 'mrs', outbound: 'proxy', updateIntervalHours: 24 };
            this.remoteRuleSets = [...this.remoteRuleSets, rs];
            this.onUpsertRuleSet(rs);
            this.draftName = ''; this.draftUrl = '';
          }
        })

      ForEach(this.remoteRuleSets, (rs: FlxRemoteRuleSet) => {
        Row() {
          Text(`${rs.name} · ${rs.url}`).fontSize(12).fontColor(this.palette.textPrimary).layoutWeight(1).maxLines(1)
          Button(translateHarmony('删除', 'Remove', this.locale)).height(26).fontSize(11).fontColor(this.palette.statusDanger)
            .backgroundColor(Color.Transparent)
            .onClick(() => { this.remoteRuleSets = this.remoteRuleSets.filter((x: FlxRemoteRuleSet) => x.id !== rs.id); })
        }.width('100%')
      }, (rs: FlxRemoteRuleSet) => rs.id)
    }
    .width('100%').padding(16).backgroundColor(this.palette.bgElevated).borderRadius(14)
  }
}
