import { expect, it, vi } from 'vitest'
import { hostViewModeForNewAgentTab } from '../storage/session-view-preferences'
import { mobileSettingsMenuGroups } from './mobile-settings-menu-items'

vi.mock('@react-native-async-storage/async-storage', () => ({
  default: {
    getItem: async (key: string) => (key === 'karas:defaultSessionView' ? 'terminal' : null)
  }
}))

it('keeps link handling and terminal preferences reachable alongside chat text settings', () => {
  const routes: string[] = []
  const [general] = mobileSettingsMenuGroups({
    push: (route) => routes.push(route),
    openExternal: (url) => routes.push(url),
    t: (_key, fallback) => fallback
  })

  for (const label of ['Browser', 'Terminal', 'Chat']) {
    general.find((item) => item.label === label)?.onPress()
  }
  expect(routes).toEqual(['/browser-settings', '/terminal-settings', '/native-chat-settings'])
})

it('opens supported agents in chat even with a legacy terminal default', async () => {
  expect(await hostViewModeForNewAgentTab('codex')).toBe('chat')
})
