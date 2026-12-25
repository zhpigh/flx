// SPDX-License-Identifier: Apache-2.0

export type FlxThemeId = 'system' | 'light' | 'dark';

export interface FlxHarmonyPalette {
  themeId: FlxThemeId;
  isDark: boolean;
  bgOuter: string;
  bgCanvas: string;
  bgSidebar: string;
  bgSidebarActive: string;
  mobileChromeBg: string;
  systemBarBg: string;
  systemBarContent: string;
  bgSubtle: string;
  bgExpand: string;
  bgElevated: string;
  bgRaised: string;
  bgInput: string;
  bgTrack: string;
  bgSegActive: string;
  borderHairline: string;
  borderStrong: string;
  textPrimary: string;
  textSecondary: string;
  textMuted: string;
  accent: string;
  accentContrast: string;
  statusSuccess: string;
  statusDanger: string;
  statusAmber: string;
  hairlineVp: number;
  zeroShadows: boolean;
}

export const FLX_THEME_IDS: ReadonlyArray<FlxThemeId> = ['system', 'light', 'dark'];

export interface FlxHarmonyPalettes {
  light: FlxHarmonyPalette;
  dark: FlxHarmonyPalette;
}

/** Pure-neutral R===G===B mirrored dual-theme aligned byte-for-byte with `design/tokens/tokens.json`. */
export const FLX_PALETTES: FlxHarmonyPalettes = {
  light: {
    themeId: 'light',
    isDark: false,
    bgOuter: '#E2E2E2',
    bgCanvas: '#ECECEC',
    bgSidebar: '#F8F8F8',
    bgSidebarActive: '#E9E9E9',
    mobileChromeBg: '#FFFFFF',
    systemBarBg: '#FFFFFF',
    systemBarContent: '#111111',
    bgSubtle: '#F5F5F5',
    bgExpand: '#F5F5F5',
    bgElevated: '#FFFFFF',
    bgRaised: '#E9E9E9',
    bgInput: 'rgba(0, 0, 0, 0.045)',
    bgTrack: 'rgba(0, 0, 0, 0.08)',
    bgSegActive: '#FFFFFF',
    borderHairline: 'rgba(0, 0, 0, 0.145)',
    borderStrong: 'rgba(0, 0, 0, 0.24)',
    textPrimary: '#111111',
    textSecondary: '#474747',
    textMuted: '#666666',
    accent: '#111111',
    accentContrast: '#FFFFFF',
    statusSuccess: '#157A4B',
    statusDanger: '#C92A2A',
    statusAmber: '#A85400',
    hairlineVp: 0.5,
    zeroShadows: true
  },
  dark: {
    themeId: 'dark',
    isDark: true,
    bgOuter: '#080808',
    bgCanvas: '#0A0A0A',
    bgSidebar: '#131313',
    bgSidebarActive: '#222222',
    mobileChromeBg: '#131313',
    systemBarBg: '#131313',
    systemBarContent: '#F5F5F5',
    bgSubtle: '#111111',
    bgExpand: '#111111',
    bgElevated: '#171717',
    bgRaised: '#222222',
    bgInput: '#121212',
    bgTrack: '#131313',
    bgSegActive: '#2C2C2C',
    borderHairline: 'rgba(255, 255, 255, 0.15)',
    borderStrong: 'rgba(255, 255, 255, 0.25)',
    textPrimary: '#F5F5F5',
    textSecondary: '#B2B2B2',
    textMuted: '#8C8C8C',
    accent: '#F5F5F5',
    accentContrast: '#0B0B0B',
    statusSuccess: '#3DD68C',
    statusDanger: '#F56565',
    statusAmber: '#F5B82E',
    hairlineVp: 0.5,
    zeroShadows: true
  }
};

export function resolveHarmonyPalette(preference: FlxThemeId, systemDark: boolean): FlxHarmonyPalette {
  if (preference === 'system') {
    return systemDark ? FLX_PALETTES.dark : FLX_PALETTES.light;
  }
  return preference === 'dark' ? FLX_PALETTES.dark : FLX_PALETTES.light;
}

export interface FlxWindowSystemBarSpec {
  statusBarColor: string;
  statusBarContentColor: string;
  navigationBarColor: string;
  navigationBarContentColor: string;
}

/**
 * Builds HarmonyOS `setWindowSystemBarProperties` colors aligned with `design/tokens/tokens.json`:
 * Light `#FFFFFF` (dark content `#111111`) / Dark `#131313` (light content `#F5F5F5`).
 */
export function buildSystemBarProperties(palette: FlxHarmonyPalette): FlxWindowSystemBarSpec {
  return {
    statusBarColor: palette.systemBarBg,
    statusBarContentColor: palette.systemBarContent,
    navigationBarColor: palette.mobileChromeBg,
    navigationBarContentColor: palette.systemBarContent
  };
}

/** Localized theme label (`系统 / 浅色 / 深色` in zh-Hans, `System / Light / Dark` in en, etc.). */
export function themeLabel(id: FlxThemeId, locale: string = 'en'): string {
  const norm = locale.replace('_', '-').toLowerCase();
  if (norm.startsWith('zh-hant') || norm.startsWith('zh-tw') || norm.startsWith('zh-hk')) {
    return id === 'light' ? '淺色' : (id === 'dark' ? '深色' : '系統');
  }
  if (norm.startsWith('zh')) {
    return id === 'light' ? '浅色' : (id === 'dark' ? '深色' : '系统');
  }
  if (norm.startsWith('ja')) {
    return id === 'light' ? 'ライト' : (id === 'dark' ? 'ダーク' : 'システム');
  }
  if (norm.startsWith('ar')) {
    return id === 'light' ? 'فاتح' : (id === 'dark' ? 'داكن' : 'النظام');
  }
  return id === 'light' ? 'Light' : (id === 'dark' ? 'Dark' : 'System');
}

/** Localized tooltip / accessibility label with localized prefix (zero Chinese leak in non-Chinese locales). */
export function themeTooltip(id: FlxThemeId, locale: string = 'en'): string {
  const norm = locale.replace('_', '-').toLowerCase();
  const label = themeLabel(id, locale);
  if (norm.startsWith('zh-hant') || norm.startsWith('zh-tw') || norm.startsWith('zh-hk')) {
    return `主題：${label}`;
  }
  if (norm.startsWith('zh')) {
    return `主题：${label}`;
  }
  if (norm.startsWith('ja')) {
    return `テーマ：${label}`;
  }
  if (norm.startsWith('ar')) {
    return `المظهر: ${label}`;
  }
  return `Theme: ${label}`;
}

/** Owner-approved theme labels strictly `系统 / 浅色 / 深色`. */
export function themeLabelZh(id: FlxThemeId): string {
  return themeLabel(id, 'zh-Hans');
}

/** Tooltip / accessibility label for zh-Hans (`主题：系统 / 浅色 / 深色`). */
export function themeTooltipZh(id: FlxThemeId): string {
  return themeTooltip(id, 'zh-Hans');
}

/** Deterministic theme cycle order for collapsed sidebar single-icon toggle. */
export function nextThemeId(id: FlxThemeId): FlxThemeId {
  if (id === 'system') {
    return 'light';
  }
  if (id === 'light') {
    return 'dark';
  }
  return 'system';
}
