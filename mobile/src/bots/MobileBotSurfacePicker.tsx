import { supportsBotTui, type BotSurface } from '../../../src/shared/bot-types'
import { MobileSegmentedControl } from '../components/controls/MobileSegmentedControl'
import { ListRow } from '../components/list/ListGroup'
import { useMobileTranslation } from '../i18n/use-mobile-translation'

export function MobileBotSurfacePicker(props: {
  agent: string
  supported: boolean
  selected: string
  disabled: boolean
  onSelect: (surface: BotSurface) => void
}) {
  const t = useMobileTranslation()
  const supportedAgent = supportsBotTui(props.agent)
  const reason = !props.supported
    ? t('bots.surface.update', 'Update Karas on this computer to use Terminal.')
    : !supportedAgent
      ? t('bots.surface.agent', 'Choose omp or Claude to use Terminal.')
      : null
  const title = t('bots.surface.title', 'Bot home')
  return (
    <ListRow
      title={title}
      subtitle={
        reason ??
        t(
          'bots.surface.detail',
          'Switching closes the current session. History and pending messages are kept.'
        )
      }
      subtitleLines={4}
      detail={
        <MobileSegmentedControl<BotSurface>
          fill
          largeTargets
          segments={[
            { value: 'chat', label: t('session.sheets.chat', 'Chat') },
            { value: 'tui', label: t('session.sheets.terminal', 'Terminal') }
          ]}
          selected={props.selected}
          disabled={props.disabled || (reason !== null && props.selected !== 'tui')}
          onSelect={(surface) => {
            if (surface !== props.selected && (surface === 'chat' || !reason)) {
              props.onSelect(surface)
            }
          }}
        />
      }
    />
  )
}
