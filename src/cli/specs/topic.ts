import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'
import type { CommandSpec } from '../discovery/command-spec'

export const TOPIC_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['topic', 'create'],
    summary: 'Create an async collaboration Topic',
    usage: 'karas topic create --owner <botId> --title <title> [--item <itemUid>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'owner', 'title', 'item']
  },
  {
    path: ['topic', 'list'],
    summary: 'List the Topics you are in, with unread counts',
    usage: 'karas topic list [--owner <botId>] [--status active|archived] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'owner', 'status']
  },
  {
    path: ['topic', 'status'],
    summary: 'What you have not seen of your Topics: unread, mentions, decisions, open questions',
    usage: 'karas topic status [--json]',
    allowedFlags: [...GLOBAL_FLAGS]
  },
  {
    path: ['topic', 'digest'],
    summary: 'A Topic at a glance: open questions, decisions, artifacts, who waits on the person',
    usage: 'karas topic digest <topicId> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'get'],
    summary: 'Show a Topic and its member roster',
    usage: 'karas topic get <topicId> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'add-member'],
    summary: 'Add a participant (worker, bot, or human) to a Topic',
    usage:
      'karas topic add-member <topicId> --kind human|bot|worker --host local|<hostId> --participant <botId|session address|terminal handle> [--role <label>] [--wakeable [true|false]] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'kind', 'host', 'participant', 'role', 'wakeable'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'notifications'],
    summary: 'Change a member’s Topic notifications',
    usage: 'karas topic notifications <topicId> --participant <id> --mode mentions|muted [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'participant', 'mode'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'retry-wake'],
    summary: 'Retry the oldest pending wake for a member',
    usage: 'karas topic retry-wake <topicId> --participant <id> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'participant'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'post'],
    summary: 'Post to a Topic as the calling session; only members named in --mentions are woken',
    usage:
      'karas topic post <topicId> --digest <one line> [--body <text>] [--kind note|artifact|question|decision|summary] [--resolves <question #>] [--mentions id1,id2] [--client-message-id <id>] [--json]',
    allowedFlags: [
      ...GLOBAL_FLAGS,
      'topicId',
      'digest',
      'body',
      'kind',
      'resolves',
      'mentions',
      'client-message-id'
    ],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'read'],
    summary: 'Read Topic events from your read position (50 at a time, at most 200)',
    usage: 'karas topic read <topicId> [--since <seq>] [--limit <n>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'since', 'limit'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'archive'],
    summary: 'Archive a Topic with a closing summary',
    usage: 'karas topic archive <topicId> [--summary <text>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'summary'],
    positionalArgs: ['topicId']
  }
]
