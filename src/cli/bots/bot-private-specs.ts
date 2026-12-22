import type { CommandSpec } from '../discovery/command-spec'
import { CLI_GLOBAL_FLAGS } from '../../shared/cli/cli-argument-boundary'

const knowledge = {
  list: 'List registered domains in your private Home chat',
  query: 'Find up to three excerpts by domain, heading or keyword',
  read: 'Read a cited domain passage or continue with its cursor',
  propose: 'Submit a redacted revision to its maintainer for review without changing the source',
  proposals: 'Read pending revisions for currently authorized domains'
}

export const BOT_PRIVATE_SPECS: CommandSpec[] = [
  {
    path: ['bots', 'guide'],
    summary: 'Get the instructions for a task in this chat',
    usage:
      'karas bots guide <pr|services|automation|workspaces|workers|items|topics|mail|chats|remote> [--json]',
    allowedFlags: [...CLI_GLOBAL_FLAGS, 'topic'],
    positionalArgs: ['topic']
  },
  {
    path: ['bots', 'inspect'],
    summary: 'Inspect a local project member from a private Home chat',
    usage:
      'karas bots inspect <list|read|search|status|diff|log> [--member <id>] [--path <relative>] [--query <literal>] [--json]',
    allowedFlags: [...CLI_GLOBAL_FLAGS, 'action', 'member', 'path', 'query'],
    positionalArgs: ['action'],
    notes: [
      'Defaults to the first member of the linked project. Use forward slashes in paths. Git requires a local checkout root. Delegate changes, installs and tests to workers.'
    ]
  },
  ...Object.entries(knowledge).map(([action, summary]): CommandSpec => ({
    path: ['bots', 'knowledge', action],
    summary,
    usage: `karas bots knowledge ${action} ${action === 'propose' ? '--source <name> --proposal <json>' : `${action === 'read' ? '--source <name> --domain <id>' : '[--source <name>] [--domain <id>]'} ${action === 'query' || action === 'read' ? '[--query <text>] ' : ''}[--cursor <cursor>]`} [--bot <id>] [--json]`,
    allowedFlags: [
      ...CLI_GLOBAL_FLAGS,
      'bot',
      'source',
      ...(action === 'propose' ? ['proposal'] : ['domain', 'cursor']),
      ...(action === 'query' || action === 'read' ? ['query'] : [])
    ],
    notes: [
      'Local owner only. In the Host profile bot-knowledge.json set sources to [{"source":"desk","root":"/absolute/notes","domains":["network"]}] and bindings to [{"botId":"ID","source":"desk","domains":["network"]}]. Include projectId when linked. Only approve material suitable for chat history. Link network.md from README.md.',
      'Use a fresh private Pi Home without mirroring. Use Pi 1.0.4+ without command arguments and a clean profile and project without MCP servers, packages or extensions. Its only tool is karas_private. Remove bindings to revoke access. After a private read, use a separate bot for sharing. Teammates can see old chats.',
      'For local debugging outside a chat, set debugKeyHash in the binding to the SHA-256 hex digest of a random key, pipe the key through stdin and pass --bot <id>. Never pass keys as arguments.',
      ...(action === 'propose'
        ? [
            'Supply domain, section, oldVersion, oldFact, newConclusion, evidence, verifiedAt (YYYY-MM-DD), applicableVersion. Proposals remain pending until handled separately.'
          ]
        : [])
    ]
  }))
]
