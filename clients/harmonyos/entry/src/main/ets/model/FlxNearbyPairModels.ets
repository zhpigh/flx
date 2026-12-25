// SPDX-License-Identifier: Apache-2.0

export type FlxPairTab = 'join' | 'share';

export type FlxPairInputKind = 'none' | 'link' | 'code' | 'cidr' | 'lan_ip' | 'raw';

export interface FlxPairInputMatch {
  kind: FlxPairInputKind;
  badgeZh: string;
  badgeEn: string;
}

export interface FlxNearbyDevice {
  nodeId: string;
  displayName: string;
  osKind: string;
  pubkeyHex: string;
  pubkeyFingerprint: string;
  lanIp: string;
  port: number;
  trusted: boolean;
  source: string;
  sasCode: string;
}

export interface FlxPairHelpItem {
  id: string;
  titleZh: string;
  titleEn: string;
  descZh: string;
  descEn: string;
  stepsZh: string[];
  stepsEn: string[];
  cliCommand?: string;
  dockerCommand?: string;
}

export interface FlxHarmonyMobileUiSpec {
  nearbyListMaxHeightPhoneVp: number;
  nearbyListMaxHeightDesktopVp: number;
  dropdownFramePaddingVp: number;
  dropdownItemRadiusVp: number;
  toastSingleLineRadiusVp: number;
  toastMultiLineRadiusVp: number;
  proxyOffLine2Zh: string;
  proxyOffLine2En: string;
  chevronCollapsed: string;
  chevronExpanded: string;
}

export const FLX_HARMONY_MOBILE_UI_SPEC: FlxHarmonyMobileUiSpec = {
  nearbyListMaxHeightPhoneVp: 116,
  nearbyListMaxHeightDesktopVp: 152,
  dropdownFramePaddingVp: 5,
  dropdownItemRadiusVp: 6,
  toastSingleLineRadiusVp: 999,
  toastMultiLineRadiusVp: 14,
  proxyOffLine2Zh: '当前不经过 flx 代理，全部流量直接连接',
  proxyOffLine2En: 'Traffic bypasses flx proxy and connects directly',
  chevronCollapsed: '\u203A',
  chevronExpanded: '\u2304'
};

export function flxChevronGlyph(expanded: boolean, isRtl: boolean = false): string {
  if (expanded) {
    return FLX_HARMONY_MOBILE_UI_SPEC.chevronExpanded;
  }
  return isRtl ? '\u2039' : FLX_HARMONY_MOBILE_UI_SPEC.chevronCollapsed;
}

export function formatProxyHeroLine2(connected: boolean, down: string, up: string, isEn: boolean): string {
  if (connected) {
    return `\u2193 ${down} \u00B7 \u2191 ${up}`;
  }
  return isEn ? FLX_HARMONY_MOBILE_UI_SPEC.proxyOffLine2En : FLX_HARMONY_MOBILE_UI_SPEC.proxyOffLine2Zh;
}

export function detectFlxPairInput(raw: string): FlxPairInputMatch {
  const s = raw.trim();
  if (s.length === 0) {
    return { kind: 'none', badgeZh: '', badgeEn: '' };
  }
  const lower = s.toLowerCase();
  if (lower.startsWith('flx://') || lower.includes('flx://pair')) {
    return { kind: 'link', badgeZh: 'flx 配对链接', badgeEn: 'flx Pair Link' };
  }
  if (/^FLX-[A-Z0-9]{4}-[A-Z0-9]{4}$/i.test(s)) {
    return { kind: 'code', badgeZh: '配对短码', badgeEn: 'Pair Short Code' };
  }
  if (/^\d{1,3}(\.\d{1,3}){3}\/\d{1,2}$/.test(s)) {
    return { kind: 'cidr', badgeZh: '局域网子网段', badgeEn: 'LAN Subnet CIDR' };
  }
  if (/^\d{1,3}(\.\d{1,3}){3}(:\d+)?$/.test(s)) {
    return { kind: 'lan_ip', badgeZh: '局域网地址', badgeEn: 'LAN Address' };
  }
  return { kind: 'raw', badgeZh: '配对凭证', badgeEn: 'Pair Token' };
}

export function buildFlxPairHelpCategories(pairUri: string, shortCode: string): FlxPairHelpItem[] {
  const token = shortCode.length > 0 ? shortCode : 'FLX-A4F9-C2E1';
  const uri = pairUri.length > 0 ? pairUri : `flx://pair?code=${token}`;
  return [
    {
      id: 'desktop',
      titleZh: '电脑',
      titleEn: 'Desktop',
      descZh: 'macOS / Windows / Linux / 鸿蒙 PC',
      descEn: 'macOS / Windows / Linux / HarmonyOS PC',
      stepsZh: [
        '在目标电脑安装并打开 flx，进入「设备组网」点击「添加设备」。',
        '扫描二维码，或粘贴配对链接 / 配对短码。',
        '双方核对 6 位安全核对码一致后点击「允许」即可直连。'
      ],
      stepsEn: [
        'Open flx on the computer and tap Add Device in Mesh.',
        'Scan QR or paste the pair link / pair short code.',
        'Confirm the matching 6-digit security code on both screens.'
      ]
    },
    {
      id: 'mobile',
      titleZh: '手机与平板',
      titleEn: 'Phone & Tablet',
      descZh: 'iOS / Android / 鸿蒙',
      descEn: 'iOS / Android / HarmonyOS',
      stepsZh: [
        '打开 flx 移动端，点击「+ 添加设备」进入扫码。',
        '对准本机二维码扫描，或从相册选择二维码图片识别。',
        '同一 Wi-Fi 下也可直接在底部「附近的设备」一键直连。'
      ],
      stepsEn: [
        'Open flx mobile and tap + Add Device -> Scan.',
        'Scan the QR code or pick a QR image from Photos.',
        'On the same Wi-Fi, connect directly from Nearby Devices.'
      ]
    },
    {
      id: 'server',
      titleZh: 'Linux 服务器 / Docker',
      titleEn: 'Linux Server / Docker',
      descZh: '自动携带当前局域网配对令牌一键接入',
      descEn: 'One-click CLI / Docker join with current LAN token',
      stepsZh: [
        '在目标服务器运行下方命令行或 Docker 容器命令即可自动加入当前局域网。'
      ],
      stepsEn: [
        'Run the Linux CLI or Docker command below on your server to join this LAN.'
      ],
      cliCommand: `curl -fsSL https://get.flx.network/install.sh | sh && flx mesh join "${uri}"`,
      dockerCommand: `docker run -d --name flx --restart unless-stopped --net=host --cap-add=NET_ADMIN ghcr.io/zhpigh/flx:latest mesh join "${uri}"`
    },
    {
      id: 'lan_devices',
      titleZh: '免装 flx 访问内网设备',
      titleEn: 'LAN Devices (No App)',
      descZh: 'NAS / 打印机 / 摄像头 — 子网路由引导',
      descEn: 'NAS / Printers / Cameras via subnet routing',
      stepsZh: [
        '在内网任意一台常在线的电脑或服务器上安装 flx 并开启「共享本地子网」。',
        '输入需要暴露的内网网段（如 192.168.1.0/24）并保存。',
        '其余组网设备无需在 NAS/打印机装软件即可直接访问内网 IP。'
      ],
      stepsEn: [
        'Enable Share Local Subnet on any always-on flx host inside the LAN.',
        'Advertise the LAN CIDR (e.g. 192.168.1.0/24).',
        'All mesh peers reach your NAS, printers, and cameras directly.'
      ]
    },
    {
      id: 'router',
      titleZh: '路由器',
      titleEn: 'Router',
      descZh: 'OpenWrt / 软路由网关一键命令与子网广播',
      descEn: 'OpenWrt / soft-router gateway & subnet broadcast',
      stepsZh: [
        '通过 SSH 登录 OpenWrt / 软路由后运行下方命令，即可将整网作为网关广播给所有组网设备。'
      ],
      stepsEn: [
        'SSH into OpenWrt / soft-router and run the command below to advertise your LAN subnet.'
      ],
      cliCommand: `opkg update && opkg install flx && flx mesh join "${uri}" --advertise-routes=192.168.1.0/24`
    }
  ];
}
