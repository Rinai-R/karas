import { LEGACY_DEFAULT_APP_FONT_FAMILY } from './app-font-family'

export type FontFamilySettings = {
  /** Inherited by the interface, chat and code fonts; '' keeps their built-in defaults. */
  globalFontFamily: string
  /** Interface font; '' or the old bundled default follows globalFontFamily. */
  appFontFamily: string
}

type FontInheritanceSettings = Partial<FontFamilySettings> | null | undefined

/** '' keeps the interface, chat and code fonts on the native system font. */
export function resolveGlobalFontFamily(settings: FontInheritanceSettings): string {
  return settings?.globalFontFamily?.trim() ?? ''
}

/** Why the old default counts as unset: profiles stored it before the global font existed. */
export function explicitAppFontFamily(settings: FontInheritanceSettings): string {
  const app = settings?.appFontFamily?.trim() ?? ''
  return app.toLowerCase() === LEGACY_DEFAULT_APP_FONT_FAMILY.toLowerCase() ? '' : app
}

/** '' falls through to the system UI font stack. */
export function resolveAppFontFamily(settings: FontInheritanceSettings): string {
  return explicitAppFontFamily(settings) || resolveGlobalFontFamily(settings)
}
