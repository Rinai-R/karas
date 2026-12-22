import React from 'react'
import { ChevronRight } from 'lucide-react'
import {
  ACCOUNT_CONNECTORS,
  type BotConnector,
  botsLinkSummary,
  connectorAdded,
  useBotConnectorAvailable,
  useIMessageSupported
} from '@/components/bots/bot-connectors'
import { BotHostSignInNotice } from '@/components/bots/BotConnectorsHostNotice'
import { connectorDescription } from '@/components/bots/bot-connector-descriptions'
import { useConnectorSetup } from '@/components/bots/ConnectorSetupDialogs'
import { BotIMessageCard } from '@/components/bots/imessage/BotIMessageCard'
import { imessageState } from '@/lib/bot-imessage-state'
import { useBotHostHas } from '@/lib/bot-host-status'
import { BOTS_CONNECTORS_RUNTIME_CAPABILITY } from '../../../../../shared/bot-runtime-capabilities'
import {
  SettingsGroup as ConnectorGroup,
  SETTINGS_GROUP_BLEED_CLASS
} from '../section-layout/SettingsGroup'
import { useGoogleHost } from '@/components/bots/google/google-connect-client'
import { slackWorkspaces } from '@/components/bots/slack/SlackWorkspacesSettings'
import { Button } from '@/components/ui/button'
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible'
import { translate } from '@/i18n/i18n'
import { useTranslate } from '@/i18n/use-translate'
import { useHostBots } from '@/lib/bot-catalog'
import { botHostTarget } from '@/lib/bot-hosts'
import type { Bot } from '../../../../../shared/bot-types'
import { SettingsSubsectionHeader } from '../form-controls/SettingsFormControls'
import type { BotSettingsComputer } from './bot-settings-computers'
import { BotAvatar } from '@/components/bots/BotAvatar'
import { openBotConnectorsTab } from '@/components/bots/bot-settings-open'

function connectorSummary(
  id: BotConnector['id'],
  bots: readonly Bot[],
  googleConnected: boolean
): string {
  if (id === 'discord' || id === 'telegram' || id === 'lark') {
    return botsLinkSummary(bots, id)
  }
  const connected =
    id === 'linear'
      ? bots.some((bot) => connectorAdded(bot, id))
      : id === 'github'
        ? bots.some((bot) => bot.github)
        : id === 'google'
          ? googleConnected
          : slackWorkspaces(bots).length > 0
  if (connected) {
    return translate('settings.bots.slackConnected', 'Connected')
  }
  const empty: Partial<Record<BotConnector['id'], string>> = {
    linear: translate('settings.bots.noLinearBots', 'No bots on Linear yet'),
    github: translate('settings.bots.noGitHubBots', 'No bots on GitHub yet'),
    google: translate('settings.bots.googleNotConnected', 'Not connected yet')
  }
  return empty[id] ?? translate('settings.bots.noSlackWorkspaces', 'No Slack workspaces yet')
}

function ComputerConnectorBot({
  bot,
  connector
}: {
  bot: Bot
  connector: BotConnector
}): React.JSX.Element {
  const t = useTranslate()
  const setup = useConnectorSetup(bot)
  const supported = useBotHostHas(bot.hostId, BOTS_CONNECTORS_RUNTIME_CAPABILITY)
  const added = connectorAdded(bot, connector.id)
  const name = `${connector.label} · ${bot.name}`
  return (
    <div className="flex items-center gap-2 py-1">
      <BotAvatar bot={bot} className="size-5 rounded-md text-xs" />
      <span className="min-w-0 flex-1 truncate text-sm">{bot.name}</span>
      <Button
        variant="ghost"
        size="xs"
        aria-label={
          added
            ? t('bots.connectors.manageNamed', 'Manage {{name}}', { name })
            : t('bots.connectors.addNamed', 'Add {{name}}', { name })
        }
        disabled={!added && !supported && connector.id !== 'google'}
        onClick={() => (added ? openBotConnectorsTab(bot) : setup.start(connector.id))}
      >
        {added ? t('bots.connectors.manage', 'Manage') : t('bots.apps.add', 'Add')}
      </Button>
      {setup.dialogs}
    </div>
  )
}

/** Where people can reach one computer's bots, and why not when its server isn't signed in. */
export function ComputerConnectors({
  computer
}: {
  computer: BotSettingsComputer
}): React.JSX.Element {
  const t = useTranslate()
  const bots = useHostBots(computer.hostId)
  const available = useBotConnectorAvailable(computer.hostId)
  const google = useGoogleHost(botHostTarget(computer.hostId))
  const googleConnected = google.status === 'ready' && google.google.accounts.length > 0
  const supported = useIMessageSupported(computer.hostId)
  const imessage = imessageState.useView(computer.hostId, supported)
  const linked = imessage && bots.find((bot) => bot.id === imessage.botId)
  return (
    <section className="space-y-3">
      <SettingsSubsectionHeader
        title={t('settings.bots.connectors', 'Connectors')}
        description={
          computer.local
            ? t('settings.bots.connectorsDescription', 'Where people can reach your bots.')
            : t('settings.bots.connectorsOnHost', 'Where people can reach the bots on {{host}}.', {
                host: computer.name
              })
        }
      />
      {computer.local ? null : (
        <BotHostSignInNotice hostId={computer.hostId} host={computer.name} />
      )}
      <ConnectorGroup>
        {ACCOUNT_CONNECTORS.filter(available).map((connector) => {
          return (
            <Collapsible key={connector.id} data-settings-row="">
              <div className={SETTINGS_GROUP_BLEED_CLASS}>
                <CollapsibleTrigger variant="full-bleed-row" className="min-h-11">
                  <span className="flex min-w-0 flex-1 items-center gap-3 px-5">
                    <connector.Icon className="size-4 shrink-0" />
                    <span className="min-w-0 flex-1 wrap-anywhere">{connector.label}</span>
                    <span className="max-w-1/2 text-right text-settings-detail font-normal text-muted-foreground">
                      {connectorSummary(connector.id, bots, googleConnected)}
                    </span>
                    <ChevronRight
                      aria-hidden
                      className="size-4 shrink-0 text-muted-foreground group-data-[state=open]:rotate-90"
                    />
                  </span>
                </CollapsibleTrigger>
              </div>
              <CollapsibleContent>
                <div className="space-y-1 pb-3 pl-7">
                  <p className="text-settings-detail text-muted-foreground">
                    {connectorDescription(connector.id)}
                  </p>
                  {bots.map((bot) => (
                    <ComputerConnectorBot key={bot.id} connector={connector} bot={bot} />
                  ))}
                </div>
              </CollapsibleContent>
            </Collapsible>
          )
        })}
        {supported && imessage && linked ? (
          <div data-settings-row="">
            <BotIMessageCard key={imessage.generation} bot={linked} card={imessage} />
          </div>
        ) : null}
      </ConnectorGroup>
    </section>
  )
}
