// SPDX-License-Identifier: Apache-2.0

export type FlxThemeId = 'system' | 'light' | 'dark';

export interface FlxHarmonyPalette {
  themeId: FlxThemeId;
  isDark: boolean;
  bgOuter: string;
  bgCanvas: string;
  bgSidebar: string;
  bgSidebarActive: string;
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
