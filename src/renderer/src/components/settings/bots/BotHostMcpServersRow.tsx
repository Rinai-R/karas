// Bot settings › Tools: whether the bot's sessions also take its host's MCP servers (Settings › MCP
// servers), above the tools only it has. Shown only by a host that serves them.
import React, { useState } from 'react'
import { ChevronRight, Plug } from 'lucide-react'
import { toast } from 'sonner'
import { Switch } from '@/components/ui/switch'
import { cn } from '@/lib/class-names'
import { useTranslate } from '@/i18n/use-translate'
import { botTarget, callBotRpc } from '@/lib/bot-hosts'
import { botToolErrorMessage } from '@/components/bots/bot-tools-client'
import { changed } from '@/components/bots/bot-tools-revision'
import type { Bot } from '../../../../../shared/bot-types'
import {
  isMcpServerOnInWorkspace,
  normalizeMcpAgentId
} from '../../../../../shared/mcp-servers/mcp-servers'
import { openMcpServersSettings } from '../navigation/open-mcp-servers-settings'
import { useMcpServers, useStableMcpTarget } from '../mcp-servers/use-mcp-servers'
import { mcpAgentLabel, mcpAgentProblemText, mcpServerTitle } from '../mcp-servers/mcp-server-words'

function HostServerNames({
  bot,
  workspaceKey
}: {
  bot: Bot
  workspaceKey: string | null
}): React.JSX.Element | null {
  const t = useTranslate()
  const target = useStableMcpTarget(botTarget(bot))
  const { list, error } = useMcpServers(target)
  const agentId = normalizeMcpAgentId(bot.agent)
  const agentProblem = list?.agentProblems?.[agentId] ?? list?.agentProblems?.[bot.agent]

  if (agentProblem) {
    const problemText = mcpAgentProblemText(agentId, agentProblem, t)
    return (
      <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
        <span
          aria-hidden
          className={cn(
            'size-1.5 shrink-0 rounded-full',
            agentProblem.kind === 'blocked' ? 'bg-status-warning' : 'bg-muted-foreground/40'
          )}
        />
        <span className="truncate" title={problemText}>
          {problemText}
        </span>
      </span>
    )
  }

  if (error) {
    return (
      <span role="alert" className="block text-xs wrap-anywhere text-destructive">
        {error}
      </span>
    )
  }
  if (!list) {
    return null
  }

  // Servers enabled for this bot's agent and effective workspace (bound project repo or bot home folder).
  // When workspaceKey is absent (e.g. shared view or older host), avoid evaluating `later`-only eligibility.
  const agentAllowed = list.servers.filter((server) => !server.agentsOff.includes(agentId))
  const names =
    workspaceKey === null
      ? null
      : agentAllowed
          .filter((server) => isMcpServerOnInWorkspace(server.workspaces, workspaceKey))
          .map((server) => mcpServerTitle(server.name))

  let text: string
  if (list.servers.length === 0) {
    text = t('settings.bots.tools.hostMcpNone', 'None on this host yet')
  } else if (agentAllowed.length === 0) {
    text = t('settings.bots.tools.hostMcpOffForAgent', 'All host servers are off for {{agent}}', {
      agent: mcpAgentLabel(agentId)
    })
  } else if (names === null) {
    text = t(
      'settings.bots.tools.hostMcpHostDefault',
      'Uses this host’s MCP server workspace settings'
    )
  } else if (names.length > 0) {
    text = names.join(', ')
  } else {
    text = t(
      'settings.bots.tools.hostMcpWorkspaceOnly',
      'Host servers are limited to specific workspaces'
    )
  }

  return (
    <span className="block truncate text-xs text-muted-foreground" title={text}>
      {text}
    </span>
  )
}

export function BotHostMcpServersRow({
  bot,
  enabled,
  workspaceKey,
  inConnectors = false
}: {
  bot: Bot
  enabled: boolean
  workspaceKey: string | null
  inConnectors?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const target = useStableMcpTarget(botTarget(bot))
  const [saving, setSaving] = useState(false)
  const title = t('settings.bots.tools.hostMcp', 'Your MCP servers')
  const set = (next: boolean): void => {
    setSaving(true)
    void callBotRpc(bot, 'bots.tools.setHostMcpServers', { botId: bot.id, enabled: next })
      .then(changed)
      .catch((error: unknown) => toast.error(botToolErrorMessage(error)))
      .finally(() => setSaving(false))
  }
  return (
    <div
      className={cn(
        'relative flex items-center gap-3 hover:bg-accent',
        inConnectors ? 'min-h-[52px] rounded-lg p-2' : 'px-4 py-3'
      )}
    >
      <span
        className={cn(
          'flex shrink-0 items-center justify-center',
          inConnectors ? 'size-5' : 'size-8 rounded-md bg-muted'
        )}
      >
        <Plug className="size-4 text-muted-foreground" />
      </span>
      <div className="min-w-0 flex-1">
        <button
          type="button"
          className="block text-left text-sm font-medium outline-none after:absolute after:inset-0 after:rounded-[inherit] focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-ring"
          onClick={() => openMcpServersSettings(target)}
        >
          {title}
        </button>
        <HostServerNames bot={bot} workspaceKey={workspaceKey} />
      </div>
      <Switch
        checked={enabled}
        aria-disabled={saving}
        pending={saving ? 'saving' : undefined}
        aria-label={title}
        onCheckedChange={(next) => {
          if (!saving) {
            set(next)
          }
        }}
      />
      <ChevronRight
        aria-hidden
        className="pointer-events-none size-4 shrink-0 text-muted-foreground"
      />
    </div>
  )
}
