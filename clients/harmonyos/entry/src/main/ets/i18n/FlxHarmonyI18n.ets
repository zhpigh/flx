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
  circleTitle: string;
  vpnShareLabel: string;
  newCircleLabel: string;
  groupsTitle: string;
  strictHoldLabel: string;
  feedbackTitle: string;
  feedbackSubtitle: string;
  feedbackPreviewBtn: string;
  feedbackConsentLabel: string;
  feedbackRouteRelay: string;
  feedbackRouteGithub: string;
  feedbackRouteMail: string;
  themeSystem: string;
  themeLight: string;
  themeDark: string;
  themeTooltipPrefix: string;
  themeHeading: string;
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
    retestConnectivity: '自动复测连通性',
    circleTitle: '畅联圈子（硬隔离）',
    vpnShareLabel: '按圈子共享 VPN',
    newCircleLabel: '高级：新建隔离圈子',
    groupsTitle: '自定义出口组',
    strictHoldLabel: 'StrictHold 守池（全离线阻断）',
    feedbackTitle: '主权脱敏反馈',
    feedbackSubtitle: '零静默上报：强制本地脱敏预览并经显式确认后提交。',
    feedbackPreviewBtn: '生成脱敏预览',
    feedbackConsentLabel: '我已核对上方脱敏内容，同意提交',
    feedbackRouteRelay: '1. 匿名直传',
    feedbackRouteGithub: '2. GitHub Issue',
    feedbackRouteMail: '3. 复制邮件诊断包',
    themeSystem: '系统',
    themeLight: '浅色',
    themeDark: '深色',
    themeTooltipPrefix: '主题：',
    themeHeading: '主题（系统 / 浅色 / 深色）'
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
    retestConnectivity: 'Retest Connectivity',
    circleTitle: 'Mesh Circle (Hard Isolation)',
    vpnShareLabel: 'Per-Circle VPN Share',
    newCircleLabel: 'Advanced: New Isolated Circle',
    groupsTitle: 'Custom Outbound Groups',
    strictHoldLabel: 'StrictHold (Fail-closed when offline)',
    feedbackTitle: 'Sovereign Feedback',
    feedbackSubtitle: 'Zero silent reporting. Mandatory local redaction preview & explicit consent.',
    feedbackPreviewBtn: 'Generate Sanitized Preview',
    feedbackConsentLabel: 'I reviewed the sanitized preview and consent to submit',
    feedbackRouteRelay: '1. Anonymous Relay',
    feedbackRouteGithub: '2. GitHub Issue',
    feedbackRouteMail: '3. Copy Email Bundle',
    themeSystem: 'System',
    themeLight: 'Light',
    themeDark: 'Dark',
    themeTooltipPrefix: 'Theme: ',
    themeHeading: 'Theme (System / Light / Dark)'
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
    retestConnectivity: '接続を再テスト',
    circleTitle: 'メッシュサークル',
    vpnShareLabel: 'サークル別 VPN 共有',
    newCircleLabel: '詳細: 新規サークル作成',
    groupsTitle: 'カスタム出口グループ',
    strictHoldLabel: 'StrictHold（オフライン時遮断）',
    feedbackTitle: '匿名フィードバック',
    feedbackSubtitle: '無断送信ゼロ・必須プレビューと明示的同意。',
    feedbackPreviewBtn: 'マスク済みプレビュー生成',
    feedbackConsentLabel: '内容を確認し送信に同意します',
    feedbackRouteRelay: '1. 匿名リレー送信',
    feedbackRouteGithub: '2. GitHub Issue',
    feedbackRouteMail: '3. メール束をコピー',
    themeSystem: 'システム',
    themeLight: 'ライト',
    themeDark: 'ダーク',
    themeTooltipPrefix: 'テーマ：',
    themeHeading: 'テーマ（システム / ライト / ダーク）'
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
    retestConnectivity: 'إعادة اختبار الاتصال',
    circleTitle: 'دائرة الشبكة (عزل صارم)',
    vpnShareLabel: 'مشاركة VPN لكل دائرة',
    newCircleLabel: 'متقدم: إنشاء دائرة معزولة',
    groupsTitle: 'مجموعات الخروج المخصصة',
    strictHoldLabel: 'StrictHold (حظر عند الانقطاع)',
    feedbackTitle: 'ملاحظات آمنة ومجهولة',
    feedbackSubtitle: 'لا إرسال صامت. معاينة منقحة إلزامية وموافقة صريحة.',
    feedbackPreviewBtn: 'إنشاء معاينة منقحة',
    feedbackConsentLabel: 'راجعت المعاينة المنقحة وأوافق على الإرسال',
    feedbackRouteRelay: '1. إرسال عبر المرحل المجهول',
    feedbackRouteGithub: '2. فتح GitHub Issue',
    feedbackRouteMail: '3. نسخ حزمة البريد',
    themeSystem: 'النظام',
    themeLight: 'فاتح',
    themeDark: 'داكن',
    themeTooltipPrefix: 'المظهر: ',
    themeHeading: 'المظهر (النظام / فاتح / داكن)'
  }
};

export function resolveHarmonyCopy(locale: string): HarmonyCopyBundle {
  const norm = locale.replace('_', '-');
  if (COPY_MAP[norm]) return COPY_MAP[norm];
  if (norm.startsWith('zh')) return COPY_MAP['zh-Hans'];
  const base = norm.split('-')[0];
  return COPY_MAP[base] ?? COPY_MAP['en'];
}
