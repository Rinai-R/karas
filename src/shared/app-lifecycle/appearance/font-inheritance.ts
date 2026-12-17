import { DEFAULT_APP_FONT_FAMILY } from './app-font-family'

export type FontFamilySettings = {
  /** Inherited by the interface, chat and code fonts; '' keeps their built-in defaults. */
  globalFontFamily: string
  /** Interface font; '' or the default name follows globalFontFamily. */
  appFontFamily: string
}

type FontInheritanceSettings = Partial<FontFamilySettings> | null | undefined

/** '' keeps the interface, chat and code fonts on their own built-in defaults. */
export function resolveGlobalFontFamily(settings: FontInheritanceSettings): string {
  return settings?.globalFontFamily?.trim() ?? ''
}

/** Why the default name counts as unset: profiles stored it before the global font existed. */
export function explicitAppFontFamily(settings: FontInheritanceSettings): string {
  const app = settings?.appFontFamily?.trim() ?? ''
  return app.toLowerCase() === DEFAULT_APP_FONT_FAMILY.toLowerCase() ? '' : app
}

export function resolveAppFontFamily(settings: FontInheritanceSettings): string {
  return (
    explicitAppFontFamily(settings) || resolveGlobalFontFamily(settings) || DEFAULT_APP_FONT_FAMILY
  )
}
