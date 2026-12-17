import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'
import type { CommandSpec } from '../discovery/command-spec'

export const SETTINGS_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['settings', 'get'],
    summary: "Show this host's Orca settings, or one value by dotted key",
    usage: 'orca settings get [--key <dotted.path>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'key'],
    examples: [
      'orca settings get --json',
      'orca settings get --key nativeChatAppearance.fontFamily'
    ]
  },
  {
    path: ['settings', 'set'],
    summary: 'Change one Orca setting by dotted key',
    usage: 'orca settings set --key <dotted.path> --value <value> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'key', 'value'],
    notes: [
      '--value is read as JSON when it parses (15, true, {"a":1}, "quoted"), otherwise as a plain string.',
      "A nested key (nativeChatAppearance.codeFontFamily) keeps the object's other fields.",
      "--value '' clears a font, so it inherits again."
    ],
    examples: [
      'orca settings set --key globalFontFamily --value Inter',
      'orca settings set --key nativeChatAppearance.codeFontFamily --value "JetBrains Mono"',
      "orca settings set --key terminalFontFamily --value ''"
    ]
  },
  {
    path: ['settings', 'fonts'],
    summary: 'Show the global, interface, chat, code, terminal and editor fonts',
    usage: 'orca settings fonts [--json]',
    allowedFlags: [...GLOBAL_FLAGS],
    notes: ['(inherit) means the font follows the global font, or the built-in default.']
  }
]
