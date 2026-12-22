import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'

const SETTING_FLAGS = [
  'name',
  'config',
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
]
const SETTINGS_USAGE =
  '[--name <name>] [--config <json>] [--enabled | --disabled] [--bot <id>] [--repo <owner/repo>] [--pr <number>] [--prompt <text>] [--cron <expression> | --interval-ms <ms>] [--timezone <zone>] [--grace-ms <ms>] [--max-rounds <count>] [--budget-ms <ms>] [--backoff <factor>] [--debounce-ms <ms>] [--max-wait-ms <ms>] [--json]'
const SETTING_NOTES = [
  'Use triggers templates --json for template IDs and configFields. Pass --config as one JSON object keyed by field key. Use secret references only, never credentials.',
  'For schedules, --interval-ms switches from cron to a fixed interval. Only builtin:loop supports --repo and --pr together to wait for a pull request to close.',
  'Use --debounce-ms and --max-wait-ms to control stream batching.'
]

export const TRIGGER_SPECS: CommandSpec[] = [
  {
    path: ['automations', 'triggers', 'templates'],
    summary: 'List built-in and plugin trigger templates, event types and configuration fields',
    usage: 'karas automations triggers templates [--json]',
    allowedFlags: [...GLOBAL_FLAGS],
    examples: ['karas automations triggers templates --json']
  },
  {
    path: ['automations', 'triggers', 'list'],
    summary: 'List trigger instances, their templates, configuration, health and available bots',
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
      'A dry run records history only. Use --deliver on an enabled, trusted instance with a bound bot to create a real bot item. Feishu and external plugins stay in shadow mode.'
    ],
    examples: [
      'karas automations triggers test builtin:github-stream --key sample',
      'karas automations triggers test builtin:schedule --deliver'
    ]
  },
  {
    path: ['automations', 'triggers', 'create'],
    summary: 'Create an independent trigger instance from a template',
    usage: `karas automations triggers create --template <templateId> ${SETTINGS_USAGE}`,
    allowedFlags: [...GLOBAL_FLAGS, 'template', ...SETTING_FLAGS],
    booleanFlags: ['enabled', 'disabled'],
    notes: ['Use result.createdId from --json for later instance commands.', ...SETTING_NOTES],
    examples: [
      'karas automations triggers create --template builtin:schedule --name "Daily review" --cron "0 9 * * *" --timezone UTC --disabled --json',
      `karas automations triggers create --template local.git-forge-demo:merge-requests --config '{"baseUrl":"https://git.example.com","repo":"acme/service"}' --disabled --json`
    ]
  },
  {
    path: ['automations', 'triggers', 'configure'],
    summary: 'Rename, edit, enable or disable a trigger instance',
    usage: `karas automations triggers configure <id> ${SETTINGS_USAGE}`,
    allowedFlags: [...GLOBAL_FLAGS, 'id', ...SETTING_FLAGS],
    booleanFlags: ['enabled', 'disabled'],
    positionalArgs: ['id'],
    notes: [
      'Use triggers list to find instance and bot IDs. Omitted settings stay unchanged. Supplying --config replaces the entire plugin configuration.',
      'Use none for --bot, --repo, --pr or --cron to clear a setting.',
      ...SETTING_NOTES
    ],
    examples: [
      'karas automations triggers configure builtin:schedule --cron "0 9 * * *" --timezone UTC --bot bot-id --enabled',
      'karas automations triggers configure builtin:loop --interval-ms 60000 --max-rounds 5 --prompt "Review progress"',
      'karas automations triggers configure builtin:github-stream --repo acme/service --disabled'
    ]
  },
  {
    path: ['automations', 'triggers', 'delete'],
    summary: 'Delete a user-created trigger instance',
    usage: 'karas automations triggers delete <id> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'id'],
    positionalArgs: ['id'],
    destructive: true,
    notes: ['Only instances marked removable in triggers list --json can be deleted.'],
    examples: ['karas automations triggers delete <id> --json']
  }
]
