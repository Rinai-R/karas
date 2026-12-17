import { CLI_GLOBAL_FLAGS as GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'
import type { CommandSpec } from '../discovery/command-spec'

export const TOPIC_COMMAND_SPECS: CommandSpec[] = [
  {
    path: ['topic', 'create'],
    summary: 'Create an async collaboration Topic',
    usage: 'orca topic create --owner <botId> --title <title> [--item <itemUid>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'owner', 'title', 'item']
  },
  {
    path: ['topic', 'list'],
    summary: 'List Topics and unread counts',
    usage:
      'orca topic list [--owner <botId>] [--participant <id>] [--status active|archived] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'owner', 'participant', 'status']
  },
  {
    path: ['topic', 'get'],
    summary: 'Show a Topic and its member roster',
    usage: 'orca topic get <topicId> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'add-member'],
    summary: 'Add a participant (worker, bot, or human) to a Topic',
    usage:
      'orca topic add-member <topicId> --kind human|bot|worker --host local|<hostId> --participant <botId|session address|terminal handle> [--role <label>] [--wakeable [true|false]] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'kind', 'host', 'participant', 'role', 'wakeable'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'post'],
    summary: 'Post to a Topic as the calling session; only members named in --mentions are woken',
    usage:
      'orca topic post <topicId> --digest <text> --body <text> [--kind note|artifact|question|decision|summary] [--mentions id1,id2] [--client-message-id <id>] [--json]',
    allowedFlags: [
      ...GLOBAL_FLAGS,
      'topicId',
      'digest',
      'body',
      'kind',
      'mentions',
      'client-message-id'
    ],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'read'],
    summary: 'Read Topic events from your read position (50 at a time, at most 200)',
    usage: 'orca topic read <topicId> --participant <id> [--since <seq>] [--limit <n>] [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'participant', 'since', 'limit'],
    positionalArgs: ['topicId']
  },
  {
    path: ['topic', 'archive'],
    summary: 'Archive a Topic with a closing summary',
    usage: 'orca topic archive <topicId> --summary <text> [--json]',
    allowedFlags: [...GLOBAL_FLAGS, 'topicId', 'summary'],
    positionalArgs: ['topicId']
  }
]
