// SPDX-License-Identifier: Apache-2.0

export type FlxThemeId =
  | 'system'
  | 'light'
  | 'dark'
  | 'midnight'
  | 'warm-paper'
  | 'high-contrast';

export interface FlxHarmonyPalette {
  themeId: FlxThemeId;
  bgCanvas: string;
  bgSidebar: string;
  bgSubtle: string;
  bgElevated: string;
  bgRaised: string;
  borderHairline: string;
  textPrimary: string;
  textSecondary: string;
  accent: string;
  accentContrast: string;
  statusSuccess: string;
  statusDanger: string;
  statusAmber: string;
}

export const FLX_THEME_IDS: ReadonlyArray<FlxThemeId> = [
  'system',
  'light',
  'dark',
  'midnight',
  'warm-paper',
  'high-contrast'
];

/** Exact hex alignment with `design/tokens/tokens.json` plus 6-theme extensions. */
export const FLX_PALETTES: Record<Exclude<FlxThemeId, 'system'>, FlxHarmonyPalette> = {
  light: {
    themeId: 'light',
    bgCanvas: '#FFFFFF',
    bgSidebar: '#F7F8FA',
    bgSubtle: '#F2F3F5',
    bgElevated: '#FFFFFF',
    bgRaised: '#ECEEF2',
    borderHairline: 'rgba(0, 0, 0, 0.07)',
    textPrimary: '#111316',
    textSecondary: '#5E6470',
    accent: '#2F6FEB',
    accentContrast: '#FFFFFF',
    statusSuccess: '#15803D',
    statusDanger: '#E5484D',
    statusAmber: '#D97706'
  },
  dark: {
    themeId: 'dark',
    bgCanvas: '#111316',
    bgSidebar: '#16181D',
    bgSubtle: '#1C1F26',
    bgElevated: '#1C1F26',
    bgRaised: '#272B35',
    borderHairline: 'rgba(255, 255, 255, 0.08)',
    textPrimary: '#F2F4F8',
    textSecondary: '#8C93A1',
    accent: '#58A6FF',
    accentContrast: '#0C1118',
    statusSuccess: '#3FB950',
    statusDanger: '#E5484D',
    statusAmber: '#F59E0B'
  },
  midnight: {
    themeId: 'midnight',
    bgCanvas: '#000000',
    bgSidebar: '#090B0E',
    bgSubtle: '#12151B',
    bgElevated: '#141820',
    bgRaised: '#1E2430',
    borderHairline: 'rgba(255, 255, 255, 0.08)',
    textPrimary: '#F2F4F8',
    textSecondary: '#8C93A1',
    accent: '#58A6FF',
    accentContrast: '#0C1118',
    statusSuccess: '#3FB950',
    statusDanger: '#E5484D',
    statusAmber: '#F59E0B'
  },
  'warm-paper': {
    themeId: 'warm-paper',
    bgCanvas: '#FAF7F2',
    bgSidebar: '#F3EFE6',
    bgSubtle: '#ECE6DA',
    bgElevated: '#FFFFFF',
    bgRaised: '#E5DEC9',
    borderHairline: 'rgba(30, 27, 24, 0.09)',
    textPrimary: '#1E1B18',
    textSecondary: '#625B53',
    accent: '#2F6FEB',
    accentContrast: '#FFFFFF',
    statusSuccess: '#15803D',
    statusDanger: '#E5484D',
    statusAmber: '#D97706'
  },
  'high-contrast': {
    themeId: 'high-contrast',
    bgCanvas: '#000000',
    bgSidebar: '#0A0A0A',
    bgSubtle: '#141414',
    bgElevated: '#1A1A1A',
    bgRaised: '#262626',
    borderHairline: 'rgba(255, 255, 255, 0.30)',
    textPrimary: '#FFFFFF',
    textSecondary: '#E5E7EB',
    accent: '#79B8FF',
    accentContrast: '#000000',
    statusSuccess: '#56D364',
    statusDanger: '#FF6B6B',
    statusAmber: '#FFB84D'
  }
};

export function resolveHarmonyPalette(preference: FlxThemeId, systemDark: boolean): FlxHarmonyPalette {
  if (preference === 'system') {
    return systemDark ? FLX_PALETTES.dark : FLX_PALETTES.light;
  }
  return FLX_PALETTES[preference];
}
