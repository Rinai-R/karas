// @protected-copy scope=file
import { useId, useState, useSyncExternalStore } from 'react'
import { SettingsSegmentedControl } from '@/components/settings/form-controls/SettingsSegmentedControl'
import { useTranslate } from '@/i18n/use-translate'
import { readBotTuiSupport, subscribeToBotChanges } from '@/lib/bot-catalog-snapshot'
import { supportsBotTui, type Bot, type BotSurface } from '../../../../shared/bot-types'
import type { ExecutionHostId } from '../../../../shared/execution-host/execution-host'

export function useBotTerminalRestriction(
  agent: string,
  hostId: ExecutionHostId,
  sourceHostId?: ExecutionHostId
): string | null {
  const t = useTranslate()
  const supported = useSyncExternalStore(
    subscribeToBotChanges,
    () =>
      readBotTuiSupport(hostId) === true &&
      (!sourceHostId || readBotTuiSupport(sourceHostId) === true)
  )
  if (!supportsBotTui(agent)) {
    return t(
      'bots.surface.agent',
      'Terminal requires an agent that can confirm messages. Choose Claude or omp.'
    )
  }
  return supported ? null : t('bots.surface.host', 'Update the host to use Terminal.')
}

export function BotSurfaceSetting({
  bot,
  update,
  disabled
}: {
  bot: Bot
  update: (changes: { surface: BotSurface }) => Promise<Bot | null>
  disabled: boolean
}): React.JSX.Element {
  const restriction = useBotTerminalRestriction(bot.agent, bot.hostId)
  const [switching, setSwitching] = useState(false)
  return (
    <div data-inset-row="" className="px-3 py-2">
      <BotSurfacePicker
        settings
        value={bot.surface ?? 'chat'}
        restriction={restriction}
        disabled={disabled || switching}
        onChange={(surface) => {
          setSwitching(true)
          void update({ surface }).finally(() => setSwitching(false))
        }}
      />
    </div>
  )
}

export function BotSurfacePicker({
  value,
  onChange,
  restriction,
  disabled,
  settings = false
}: {
  value: BotSurface
  onChange: (surface: BotSurface) => void
  restriction: string | null
  disabled?: boolean
  settings?: boolean
}): React.JSX.Element {
  const t = useTranslate()
  const label = useId()
  const help = useId()
  const description =
    restriction ??
    (settings
      ? t(
          'bots.surface.switch',
          'Switching closes the current session. History and pending messages are kept.'
        )
      : null)
  return (
    <div className="min-w-0 space-y-1">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span id={label} className="text-sm font-medium">
          {t('bots.surface.label', 'Open Home in')}
        </span>
        <SettingsSegmentedControl<BotSurface>
          ariaLabelledBy={label}
          ariaDescribedBy={description ? help : undefined}
          size="sm"
          value={value}
          options={[
            { value: 'chat', label: t('bots.surface.chat', 'Chat'), disabled },
            {
              value: 'tui',
              label: t('bots.surface.terminal', 'Terminal (TUI)'),
              disabled: disabled || !!restriction
            }
          ]}
          onChange={(next) => {
            if (next !== value) {
              onChange(next)
            }
          }}
        />
      </div>
      {description ? (
        <p id={help} className="text-xs text-muted-foreground">
          {description}
        </p>
      ) : null}
    </div>
  )
}
