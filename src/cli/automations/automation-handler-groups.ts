import type { HandlerGroup } from '../dispatch/handler-group-manifest'
import { TRIGGER_SPECS } from './trigger-specs'

export const AUTOMATION_HANDLER_GROUPS: HandlerGroup[] = [
  {
    name: 'automations',
    keys: [
      'automations list',
      'automations show',
      'automations create',
      'automations watch-pr',
      'automations edit',
      'automations remove',
      'automations run',
      'automations runs',
      'automations cancel-run',
      'automations trigger-options'
    ],
    load: async () => (await import('./automations.js')).AUTOMATION_HANDLERS
  },
  {
    name: 'triggers',
    keys: TRIGGER_SPECS.map(({ path }) => path.join(' ')),
    load: async () => (await import('./trigger-management.js')).TRIGGER_HANDLERS
  }
]
