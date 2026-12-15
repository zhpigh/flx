// SPDX-License-Identifier: Apache-2.0

/**
 * Multi-language catalog with deterministic BCP-47 fallback (`zh-Hans`, `zh-Hant`, `en`, `ja`, `ko`, `ar` RTL)
 * aligned with `locales/manifest.json` and Wave 18B terminology.
 */

export interface HarmonyCopyBundle {
  dir: 'ltr' | 'rtl';
  modeRule: string;
  modeGlobal: string;
  autoSelectTitle: string;
  connect: string;
  disconnect: string;
  tabConnect: string;
  tabNodes: string;
  tabRules: string;
  tabMesh: string;
  permanentPairTitle: string;
  regenerateCode: string;
  advancedRelay: string;
  disconnectKeep: string;
  reconnect: string;
  forgetDevice: string;
  subSovereigntyTitle: string;
  shareNodesOnly: string;
  shareFull: string;
  shareReject: string;
  networkGuideTitle: string;
  retestConnectivity: string;
}

const COPY_MAP: Record<string, HarmonyCopyBundle> = {
  'zh-Hans': {
    dir: 'ltr',
    modeRule: '规则',
    modeGlobal: '全局',
    autoSelectTitle: '自动选择（速度优先）',
    connect: '连接',
    disconnect: '断开',
    tabConnect: '连接',
    tabNodes: '节点',
    tabRules: '规则',
    tabMesh: '畅联',
    permanentPairTitle: '本机永久配对码（永不过期 · 首次审批）',
    regenerateCode: '重新生成',
    advancedRelay: '高级中继地址（默认自动，无需配置）',
    disconnectKeep: '断开并保留记录',
    reconnect: '一键重连',
    forgetDevice: '忘记设备',
    subSovereigntyTitle: '订阅主权共享（默认仅展示摘要，不泄露链接）',
    shareNodesOnly: '仅共享节点',
    shareFull: '完整共享',
    shareReject: '拒绝',
    networkGuideTitle: '鸿蒙后台保活与本地网络引导',
    retestConnectivity: '自动复测连通性'
  },
  'en': {
    dir: 'ltr',
    modeRule: 'Rule',
    modeGlobal: 'Global',
    autoSelectTitle: 'Auto Select (Fastest)',
    connect: 'Connect',
    disconnect: 'Disconnect',
    tabConnect: 'Connect',
    tabNodes: 'Nodes',
    tabRules: 'Rules',
    tabMesh: 'Mesh',
    permanentPairTitle: 'Permanent Device Code (Never Expires · First-Time Approval)',
    regenerateCode: 'Regenerate',
    advancedRelay: 'Advanced Relay URL (Auto by default)',
    disconnectKeep: 'Disconnect (Keep)',
    reconnect: 'Reconnect',
    forgetDevice: 'Forget Device',
    subSovereigntyTitle: 'Subscription Sovereignty (Summary Only by Default)',
    shareNodesOnly: 'Nodes Only',
    shareFull: 'Full Share',
    shareReject: 'Reject',
    networkGuideTitle: 'HarmonyOS Background & Local Network Guide',
    retestConnectivity: 'Retest Connectivity'
  },
  'ja': {
    dir: 'ltr',
    modeRule: 'ルール',
    modeGlobal: 'グローバル',
    autoSelectTitle: '自動選択（速度優先）',
    connect: '接続',
    disconnect: '切断',
    tabConnect: '接続',
    tabNodes: 'ノード',
    tabRules: 'ルール',
    tabMesh: 'メッシュ',
    permanentPairTitle: '永続ペアリングコード（初回承認）',
    regenerateCode: '再生成',
    advancedRelay: '高度なリレー設定（自動）',
    disconnectKeep: '記録を残して切断',
    reconnect: '再接続',
    forgetDevice: 'デバイスを削除',
    subSovereigntyTitle: 'サブスクリプション主権共有',
    shareNodesOnly: 'ノードのみ',
    shareFull: '完全共有',
    shareReject: '拒否',
    networkGuideTitle: 'HarmonyOS バックグラウンド・LANガイド',
    retestConnectivity: '接続を再テスト'
  },
  'ar': {
    dir: 'rtl',
    modeRule: 'قواعد',
    modeGlobal: 'شامل',
    autoSelectTitle: 'اختيار تلقائي (الأسرع)',
    connect: 'اتصال',
    disconnect: 'قطع الاتصال',
    tabConnect: 'اتصال',
    tabNodes: 'العقد',
    tabRules: 'القواعد',
    tabMesh: 'الشبكة',
    permanentPairTitle: 'رمز إقران دائم (موافقة أول مرة)',
    regenerateCode: 'إعادة إنشاء',
    advancedRelay: 'إعدادات المرحل المتقدمة',
    disconnectKeep: 'فصل مع الحفظ',
    reconnect: 'إعادة الاتصال',
    forgetDevice: 'نسيان الجهاز',
    subSovereigntyTitle: 'سيادة مشاركة الاشتراكات',
    shareNodesOnly: 'العقد فقط',
    shareFull: 'مشاركة كاملة',
    shareReject: 'رفض',
    networkGuideTitle: 'دليل الخلفية والشبكة المحلية',
    retestConnectivity: 'إعادة اختبار الاتصال'
  }
};

export function resolveHarmonyCopy(locale: string): HarmonyCopyBundle {
  const norm = locale.replace('_', '-');
  if (COPY_MAP[norm]) return COPY_MAP[norm];
  if (norm.startsWith('zh')) return COPY_MAP['zh-Hans'];
  const base = norm.split('-')[0];
  return COPY_MAP[base] ?? COPY_MAP['en'];
}
