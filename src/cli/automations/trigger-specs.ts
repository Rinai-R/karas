import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'

export const TRIGGER_SPECS: CommandSpec[] = [
  {
    path: ['automations', 'triggers', 'list'],
    summary: 'List trigger sources, their configuration and available bots',
    usage: 'karas automations triggers list [--json]',
    allowedFlags: [...GLOBAL_FLAGS],
    examples: ['karas automations triggers list']
  },
  {
    path: ['automations', 'triggers', 'health'],
    summary: 'Show trigger health, cursors and recent delivery history',
    usage: 'karas automations triggers health [--json]',
    allowedFlags: [...GLOBAL_FLAGS],
    examples: ['karas automations triggers health --json']
  },
  {
    path: ['automations', 'triggers', 'test'],
    summary: 'Send synthetic events to a trigger source in dry-run mode by default',
    usage: 'karas automations triggers test <id> [--key <key>] [--dry-run | --deliver] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'id', 'key', 'dry-run', 'deliver'],
    booleanFlags: ['dry-run', 'deliver'],
    positionalArgs: ['id'],
    notes: [
      'A dry run records history only. Use --deliver to create a real bot item. The Feishu stream always stays in shadow mode.'
    ],
    examples: [
      'karas automations triggers test builtin:github-stream --key sample',
      'karas automations triggers test builtin:schedule --deliver'
    ]
  },
  {
    path: ['automations', 'triggers', 'configure'],
    summary: 'Change a trigger source or enable or disable it',
    usage:
      'karas automations triggers configure <id> [--enabled | --disabled] [--bot <id>] [--repo <owner/repo>] [--pr <number>] [--prompt <text>] [--cron <expression> | --interval-ms <ms>] [--timezone <zone>] [--grace-ms <ms>] [--max-rounds <count>] [--budget-ms <ms>] [--backoff <factor>] [--debounce-ms <ms>] [--max-wait-ms <ms>] [--json]',
    allowedFlags: [
      ...GLOBAL_FLAGS,
      'id',
      'enabled',
      'disabled',
      'bot',
      'repo',
      'pr',
      'prompt',
      'cron',
      'interval-ms',
      'timezone',
      'grace-ms',
      'max-rounds',
      'budget-ms',
      'backoff',
      'debounce-ms',
      'max-wait-ms'
    ],
    booleanFlags: ['enabled', 'disabled'],
    positionalArgs: ['id'],
    notes: [
      'Use triggers list to find source and bot IDs. Omit fields to keep them. Use none for --bot, --repo, --pr or --cron to clear a setting.',
      'For schedules, --interval-ms switches from cron to a fixed interval. For loops, set --repo and --pr together to wait for a pull request to close.',
      'Use --debounce-ms and --max-wait-ms to control stream batching.'
    ],
    examples: [
      'karas automations triggers configure builtin:schedule --cron "0 9 * * *" --timezone UTC --bot bot-id --enabled',
      'karas automations triggers configure builtin:loop --interval-ms 60000 --max-rounds 5 --prompt "Review progress"',
      'karas automations triggers configure builtin:github-stream --repo acme/app --disabled'
    ]
  }
]
