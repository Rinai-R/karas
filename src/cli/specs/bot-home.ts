import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'

export const BOT_HOME_SPECS: CommandSpec[] = [
  {
    path: ['bot', 'create'],
    summary: 'Create a bot with local owner approval or propose one with --offer',
    usage:
      'karas bot create --name <name> [--agent <agent>] [--surface chat|tui] [--json]\n  karas bot create --offer --name <name> --purpose <one sentence> [--on <saved Karas server>] [--template <id>] [--agent <agent>] [--surface chat|tui] [--model <id>] [--effort <level>] [--watches <text>] [--does <text>] [--reports <text>] [--worktree <selector>]... [--json]',
    allowedFlags: [
      ...GLOBAL_FLAGS,
      'name',
      'offer',
      'surface',
      'on',
      'purpose',
      'template',
      'agent',
      'model',
      'effort',
      'watches',
      'does',
      'reports',
      'worktree'
    ],
    repeatableFlags: ['worktree'],
    booleanFlags: ['offer'],
    notes: [
      'From a local owner terminal, approve the creation in Karas. Home defaults to chat. Terminal Home (--surface tui) supports omp and claude.',
      'From a bot chat use --offer. Karas shows the owner a card and creates the bot only when they accept it. The following options apply to offers.',
      '--on names the saved Karas server where the bot would live. Omit it to propose a bot on this chat’s computer. --environment still selects the runtime receiving the command. A remote offer requires remote creation support to accept and cannot include --worktree.',
      '--purpose becomes the first line of its SOUL.md, written before its first turn; it starts by reading and reporting only. --template takes a built-in template id (pr-review, release, support…; a wrong id lists them all) and fills --name, --purpose, --watches, --does and --reports when you leave them out.',
      "--worktree takes id:<id> or name:<workspace name>, as `karas worktree ps` shows them; the new bot's first turn takes each over. Repeat it for several.",
      '--agent: the agent the new bot runs on (claude, codex…; a wrong id lists them all). Your owner sees it on the card and can change it. Default: the agent you run on.',
      '--model and --effort propose a model id and reasoning effort for that agent.'
    ]
  },
  {
    path: ['bot', 'update'],
    summary: 'Change a bot’s Home with local owner approval',
    usage:
      'karas bot update <id> --surface chat|tui [--confirm-close --expected-generation <number>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'id', 'surface', 'confirm-close', 'expected-generation'],
    positionalArgs: ['id'],
    booleanFlags: ['confirm-close'],
    notes: [
      'Approve the request in Karas. If the host requires closing Home, review work and unsent input before confirming with the generation it returned.'
    ]
  },
  {
    path: ['bot', 'inbox', 'read'],
    summary: 'Read one complete message in the bot’s local terminal Home',
    usage: 'karas bot inbox read <id> [--cursor <cursor>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'id', 'cursor'],
    positionalArgs: ['id'],
    notes: [
      'Pass nextCursor to --cursor until you have read every page. Only the final page includes the receipt. Reading alone leaves the message pending.'
    ]
  },
  {
    path: ['bot', 'inbox', 'ack'],
    summary: 'Acknowledge a complete message before acting on it',
    usage: 'karas bot inbox ack <id> --receipt <receipt> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'id', 'receipt'],
    positionalArgs: ['id']
  },
  {
    path: ['bot', 'inbox', 'reply'],
    summary: 'Return the result of an acknowledged automation to the host',
    usage: 'karas bot inbox reply <id> --reply <text> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'id', 'reply'],
    positionalArgs: ['id']
  }
]
