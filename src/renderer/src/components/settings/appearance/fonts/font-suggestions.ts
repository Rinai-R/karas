export function mergeFontSuggestions(
  systemFonts: readonly string[],
  previousFonts: readonly string[]
): string[] {
  // Keep every installed font searchable even if rendering is capped later.
  return Array.from(new Set([...systemFonts, ...previousFonts]))
}

/** Plugin families first: they are few and would otherwise sink into the installed list. */
export function withPluginFontSuggestions(
  suggestions: readonly string[],
  pluginFamilies: readonly string[]
): string[] {
  return pluginFamilies.length === 0
    ? [...suggestions]
    : Array.from(new Set([...pluginFamilies, ...suggestions]))
}

export function getFallbackTerminalFonts(): string[] {
  const nav =
    typeof navigator !== 'undefined'
      ? (navigator as Navigator & { userAgentData?: { platform?: string } })
      : null
  const platform = nav ? (nav.userAgentData?.platform ?? nav.platform ?? '') : ''
  const normalizedPlatform = platform.toLowerCase()

  if (normalizedPlatform.includes('mac')) {
    return ['SF Mono', 'Menlo', 'Monaco', 'JetBrains Mono', 'Fira Code']
  }

  if (normalizedPlatform.includes('win')) {
    return ['Cascadia Mono', 'Consolas', 'Lucida Console', 'JetBrains Mono', 'Fira Code']
  }

  return [
    'JetBrains Mono',
    'Fira Code',
    'DejaVu Sans Mono',
    'Liberation Mono',
    'Ubuntu Mono',
    'Noto Sans Mono'
  ]
}
