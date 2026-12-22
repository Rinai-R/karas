const primarySections = new Map<string, number>(
  [
    'general',
    'appearance',
    'notifications',
    'shortcuts',
    'chat',
    'input',
    'terminal',
    'agents',
    'accounts',
    'mcp-servers',
    'integrations',
    'share-skills',
    'plugins',
    'bots',
    'automations',
    'servers',
    'ssh',
    'mobile',
    'developer-permissions',
    'privacy',
    'updates'
  ].map((id, index) => [id, index])
)

export function partitionSettingsSections<T extends { id: string; bot?: unknown }>(
  sections: readonly T[]
): { main: T[]; extras: T[] } {
  const main: T[] = []
  const extras: T[] = []
  for (const section of sections) {
    if (section.id === 'setup-guide') {
      continue
    }
    if (primarySections.has(section.id) || section.bot) {
      main.push(section)
    } else {
      extras.push(section)
    }
  }
  main.sort(
    (a, b) => (primarySections.get(a.id) ?? Infinity) - (primarySections.get(b.id) ?? Infinity)
  )
  return { main, extras }
}
