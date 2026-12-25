// SPDX-License-Identifier: Apache-2.0

/**
 * Dynamic-pack-backed i18n catalog for HarmonyOS NEXT.
 * Exposes all 30 options (`system` + 29 languages matching `FLX_LANG_OPTS`).
 * Built-in compiled bundles contain strictly `zh-CN` (`zh-Hans`) and `en`;
 * the other 27 languages load dynamically from `filesDir/i18n/<lang>.json` or remote mirror,
 * with 100% silent English fallback on load failure (zero error toast/dialog).
 */

export interface HarmonyLanguageOption {
  code: string;
  label: string;
}

export const HARMONY_LANGUAGE_OPTIONS: HarmonyLanguageOption[] = [
  { code: 'system', label: 'System' },
  { code: 'zh-CN', label: '简体中文' },
  { code: 'zh-TW', label: '繁體中文' },
  { code: 'en', label: 'English' },
  { code: 'ja', label: '日本語' },
  { code: 'ko', label: '한국어' },
  { code: 'fr', label: 'Français' },
  { code: 'de', label: 'Deutsch' },
  { code: 'es', label: 'Español' },
  { code: 'pt', label: 'Português' },
  { code: 'it', label: 'Italiano' },
  { code: 'nl', label: 'Nederlands' },
  { code: 'ru', label: 'Русский' },
  { code: 'uk', label: 'Українська' },
  { code: 'pl', label: 'Polski' },
  { code: 'tr', label: 'Türkçe' },
  { code: 'ar', label: 'العربية' },
  { code: 'fa', label: 'فارسی' },
  { code: 'he', label: 'עברית' },
  { code: 'hi', label: 'हिन्दी' },
  { code: 'th', label: 'ไทย' },
  { code: 'vi', label: 'Tiếng Việt' },
  { code: 'id', label: 'Bahasa Indonesia' },
  { code: 'ms', label: 'Bahasa Melayu' },
  { code: 'sv', label: 'Svenska' },
  { code: 'da', label: 'Dansk' },
  { code: 'nb', label: 'Norsk' },
  { code: 'fi', label: 'Suomi' },
  { code: 'cs', label: 'Čeština' },
  { code: 'el', label: 'Ελληνικά' }
];

export const DYNAMIC_PACK_BASE_URLS: string[] = [
  'https://raw.githubusercontent.com/zhpigh/flx/master/design/i18n/packs',
  'https://cdn.jsdelivr.net/gh/zhpigh/flx@master/design/i18n/packs'
];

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
  createBtn: string;
  removeBtn: string;
  saveGroupBtn: string;
  activeExitsTitle: string;
  onLabel: string;
  offLabel: string;
  filterLabel: string;
  sortLabel: string;
  approve: string;
  rejectBtn: string;
  nodesAndSubs: string;
  rulesAndDb: string;
  activeTag: string;
  autoSync: string;
  approvalTag: string;
  testRulesBtn: string;
  langLoading: string;
  langLoadingShort: string;
  langLoadingFmt: string;
}

const BUILTIN_ZH: HarmonyCopyBundle = {
  dir: 'ltr',
  modeRule: '规则',
  modeGlobal: '全局',
  autoSelectTitle: '自动选择（速度优先）',
  connect: '连接',
  disconnect: '断开',
  tabConnect: '连接',
  tabNodes: '节点',
  tabRules: '规则',
  tabMesh: '组网',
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
  circleTitle: '组网圈子（硬隔离）',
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
  themeHeading: '主题（系统 / 浅色 / 深色）',
  createBtn: '创建',
  removeBtn: '删除',
  saveGroupBtn: '保存出口组',
  activeExitsTitle: '当前活跃出口',
  onLabel: '已开启',
  offLabel: '已关闭',
  filterLabel: '全部',
  sortLabel: '默认排序',
  approve: '批准',
  rejectBtn: '拒绝',
  nodesAndSubs: '节点与订阅',
  rulesAndDb: '规则与规则库',
  activeTag: '使用中',
  autoSync: '自动同步',
  approvalTag: '需审批',
  testRulesBtn: '测试分流规则命中',
  langLoading: '正在加载语言包…',
  langLoadingShort: '加载中…',
  langLoadingFmt: '正在加载 {0} 语言包…'
};

const BUILTIN_EN: HarmonyCopyBundle = {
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
  themeHeading: 'Theme (System / Light / Dark)',
  createBtn: 'Create',
  removeBtn: 'Remove',
  saveGroupBtn: 'Save Group',
  activeExitsTitle: 'Active Exits',
  onLabel: 'ON',
  offLabel: 'OFF',
  filterLabel: 'All',
  sortLabel: 'Default Order',
  approve: 'Approve',
  rejectBtn: 'Reject',
  nodesAndSubs: 'Nodes & Subs',
  rulesAndDb: 'Rules & Rule DB',
  activeTag: 'ACTIVE',
  autoSync: 'Auto Sync',
  approvalTag: 'Approval',
  testRulesBtn: 'Test Routing Rules',
  langLoading: 'Loading language pack…',
  langLoadingShort: 'Loading…',
  langLoadingFmt: 'Loading {0} language pack…'
};

const NON_ZH_PREFIXES: string[] = [
  'en', 'ja', 'ko', 'fr', 'de', 'es', 'pt', 'it', 'nl', 'ru', 'uk', 'pl', 'tr',
  'ar', 'fa', 'he', 'hi', 'th', 'vi', 'id', 'ms', 'sv', 'da', 'nb', 'fi', 'cs', 'el'
];

const DYNAMIC_CACHE: Map<string, HarmonyCopyBundle> = new Map<string, HarmonyCopyBundle>();
const DYNAMIC_V1_CACHE: Map<string, Record<string, string>> = new Map<string, Record<string, string>>();
let loadingLanguageCode: string | null = null;

export function getLoadingLanguageCode(): string | null {
  return loadingLanguageCode;
}

export function setLoadingLanguageCode(code: string | null): void {
  loadingLanguageCode = code;
}

export function normalizeHarmonyLocale(raw: string): string {
  const norm = raw.trim().replace('_', '-').toLowerCase();
  if (norm === '' || norm === 'system' || norm === 'auto') {
    return 'system';
  }
  if (norm.startsWith('zh-hant') || norm.startsWith('zh-tw') || norm.startsWith('zh-hk') || norm.startsWith('zh-mo')) {
    return 'zh-TW';
  }
  if (norm === 'zh' || norm.startsWith('zh-hans') || norm.startsWith('zh-cn') || norm.startsWith('zh-sg')) {
    return 'zh-CN';
  }
  for (let i = 0; i < NON_ZH_PREFIXES.length; i++) {
    const pfx = NON_ZH_PREFIXES[i];
    if (norm === pfx || norm.startsWith(`${pfx}-`)) {
      return pfx;
    }
  }
  return 'en';
}

export function registerDynamicHarmonyPack(code: string, packJson: string): boolean {
  const canon = normalizeHarmonyLocale(code);
  if (canon === 'zh-CN' || canon === 'en' || canon === 'system') {
    return true;
  }
  try {
    const parsed = JSON.parse(packJson) as Record<string, Object>;
    const h = parsed['harmony'] as Record<string, string> | undefined;
    if (!h) {
      return false;
    }
    const dir: 'ltr' | 'rtl' = parsed['dir'] === 'rtl' ? 'rtl' : 'ltr';
    const merged: HarmonyCopyBundle = {
      dir,
      modeRule: h['modeRule'] ?? BUILTIN_EN.modeRule,
      modeGlobal: h['modeGlobal'] ?? BUILTIN_EN.modeGlobal,
      autoSelectTitle: h['autoSelectTitle'] ?? BUILTIN_EN.autoSelectTitle,
      connect: h['connect'] ?? BUILTIN_EN.connect,
      disconnect: h['disconnect'] ?? BUILTIN_EN.disconnect,
      tabConnect: h['tabConnect'] ?? BUILTIN_EN.tabConnect,
      tabNodes: h['tabNodes'] ?? BUILTIN_EN.tabNodes,
      tabRules: h['tabRules'] ?? BUILTIN_EN.tabRules,
      tabMesh: h['tabMesh'] ?? BUILTIN_EN.tabMesh,
      permanentPairTitle: h['permanentPairTitle'] ?? BUILTIN_EN.permanentPairTitle,
      regenerateCode: h['regenerateCode'] ?? BUILTIN_EN.regenerateCode,
      advancedRelay: h['advancedRelay'] ?? BUILTIN_EN.advancedRelay,
      disconnectKeep: h['disconnectKeep'] ?? BUILTIN_EN.disconnectKeep,
      reconnect: h['reconnect'] ?? BUILTIN_EN.reconnect,
      forgetDevice: h['forgetDevice'] ?? BUILTIN_EN.forgetDevice,
      subSovereigntyTitle: h['subSovereigntyTitle'] ?? BUILTIN_EN.subSovereigntyTitle,
      shareNodesOnly: h['shareNodesOnly'] ?? BUILTIN_EN.shareNodesOnly,
      shareFull: h['shareFull'] ?? BUILTIN_EN.shareFull,
      shareReject: h['shareReject'] ?? BUILTIN_EN.shareReject,
      networkGuideTitle: h['networkGuideTitle'] ?? BUILTIN_EN.networkGuideTitle,
      retestConnectivity: h['retestConnectivity'] ?? BUILTIN_EN.retestConnectivity,
      circleTitle: h['circleTitle'] ?? BUILTIN_EN.circleTitle,
      vpnShareLabel: h['vpnShareLabel'] ?? BUILTIN_EN.vpnShareLabel,
      newCircleLabel: h['newCircleLabel'] ?? BUILTIN_EN.newCircleLabel,
      groupsTitle: h['groupsTitle'] ?? BUILTIN_EN.groupsTitle,
      strictHoldLabel: h['strictHoldLabel'] ?? BUILTIN_EN.strictHoldLabel,
      feedbackTitle: h['feedbackTitle'] ?? BUILTIN_EN.feedbackTitle,
      feedbackSubtitle: h['feedbackSubtitle'] ?? BUILTIN_EN.feedbackSubtitle,
      feedbackPreviewBtn: h['feedbackPreviewBtn'] ?? BUILTIN_EN.feedbackPreviewBtn,
      feedbackConsentLabel: h['feedbackConsentLabel'] ?? BUILTIN_EN.feedbackConsentLabel,
      feedbackRouteRelay: h['feedbackRouteRelay'] ?? BUILTIN_EN.feedbackRouteRelay,
      feedbackRouteGithub: h['feedbackRouteGithub'] ?? BUILTIN_EN.feedbackRouteGithub,
      feedbackRouteMail: h['feedbackRouteMail'] ?? BUILTIN_EN.feedbackRouteMail,
      themeSystem: h['themeSystem'] ?? BUILTIN_EN.themeSystem,
      themeLight: h['themeLight'] ?? BUILTIN_EN.themeLight,
      themeDark: h['themeDark'] ?? BUILTIN_EN.themeDark,
      themeTooltipPrefix: h['themeTooltipPrefix'] ?? BUILTIN_EN.themeTooltipPrefix,
      themeHeading: h['themeHeading'] ?? BUILTIN_EN.themeHeading,
      createBtn: h['createBtn'] ?? BUILTIN_EN.createBtn,
      removeBtn: h['removeBtn'] ?? BUILTIN_EN.removeBtn,
      saveGroupBtn: h['saveGroupBtn'] ?? BUILTIN_EN.saveGroupBtn,
      activeExitsTitle: h['activeExitsTitle'] ?? BUILTIN_EN.activeExitsTitle,
      onLabel: h['onLabel'] ?? BUILTIN_EN.onLabel,
      offLabel: h['offLabel'] ?? BUILTIN_EN.offLabel,
      filterLabel: h['filterLabel'] ?? BUILTIN_EN.filterLabel,
      sortLabel: h['sortLabel'] ?? BUILTIN_EN.sortLabel,
      approve: h['approve'] ?? BUILTIN_EN.approve,
      rejectBtn: h['rejectBtn'] ?? BUILTIN_EN.rejectBtn,
      nodesAndSubs: h['nodesAndSubs'] ?? BUILTIN_EN.nodesAndSubs,
      rulesAndDb: h['rulesAndDb'] ?? BUILTIN_EN.rulesAndDb,
      activeTag: h['activeTag'] ?? BUILTIN_EN.activeTag,
      autoSync: h['autoSync'] ?? BUILTIN_EN.autoSync,
      approvalTag: h['approvalTag'] ?? BUILTIN_EN.approvalTag,
      testRulesBtn: h['testRulesBtn'] ?? BUILTIN_EN.testRulesBtn,
      langLoading: h['langLoading'] ?? BUILTIN_EN.langLoading,
      langLoadingShort: h['langLoadingShort'] ?? BUILTIN_EN.langLoadingShort,
      langLoadingFmt: h['langLoadingFmt'] ?? BUILTIN_EN.langLoadingFmt
    };
    DYNAMIC_CACHE.set(canon, merged);
    const v1Map = parsed['v1'] as Record<string, string> | undefined;
    if (v1Map) {
      DYNAMIC_V1_CACHE.set(canon, v1Map);
    }
    return true;
  } catch {
    return false;
  }
}

export function isRtlLocale(locale: string): boolean {
  const canon = normalizeHarmonyLocale(locale);
  const cached = DYNAMIC_CACHE.get(canon);
  if (cached) {
    return cached.dir === 'rtl';
  }
  return canon === 'ar' || canon === 'fa' || canon === 'he';
}

export function translateHarmony(zh: string, en: string, locale: string): string {
  const canon = normalizeHarmonyLocale(locale);
  if (canon === 'zh-CN') {
    return zh;
  }
  if (canon !== 'en' && canon !== 'system') {
    const v1 = DYNAMIC_V1_CACHE.get(canon);
    if (v1 && v1[zh]) {
      return v1[zh];
    }
  }
  return en;
}

export function resolveHarmonyCopy(locale: string): HarmonyCopyBundle {
  const canon = normalizeHarmonyLocale(locale);
  if (canon === 'zh-CN') {
    return BUILTIN_ZH;
  }
  if (canon === 'en' || canon === 'system') {
    return BUILTIN_EN;
  }
  return DYNAMIC_CACHE.get(canon) ?? BUILTIN_EN;
}
