import { MousePointerClick, Network } from 'lucide-react'
import { appStoreActions } from '@/store/actions'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsNavigationRow } from '../form-controls/SettingsNavigationRow'
import { matchesSettingsSearch } from '../search/settings-search'
import { SettingsGroup } from '../section-layout/SettingsGroup'

/** Links to what agents can do beyond their own chat; each opens a page of its own. */
export function ChatAgentCapabilities({
  showComputerUse,
  forceVisible
}: {
  showComputerUse: boolean
  forceVisible: boolean
}): React.JSX.Element | null {
  const t = useTranslate()
  const query = useAppStoreKey('settingsSearchQuery')
  const title = t('settings.pages.chat.capabilitiesGroup', 'Agent capabilities')
  const rows = [
    {
      pane: 'orchestration' as const,
      icon: <Network className="size-5" />,
      title: t('auto.hooks.useSettingsNavigationMetadata.58a868e8e4', 'Orchestration'),
      description: t(
        'auto.hooks.useSettingsNavigationMetadata.cd50cec5d7',
        'Coordinate multiple coding agents through Karas.'
      )
    },
    ...(showComputerUse
      ? [
          {
            pane: 'computer-use' as const,
            icon: <MousePointerClick className="size-5" />,
            title: t('auto.hooks.useSettingsNavigationMetadata.b35e92364b', 'Computer Use'),
            description: t(
              'auto.hooks.useSettingsNavigationMetadata.0059bd17f3',
              'Enable agents to control any app on your computer.'
            )
          }
        ]
      : [])
  ]
  const showAll = forceVisible || matchesSettingsSearch(query, [{ title }])
  const shown = rows.filter((row) => showAll || matchesSettingsSearch(query, [row]))
  if (shown.length === 0) {
    return null
  }
  return (
    <SettingsGroup id="chat-capabilities" title={title}>
      {shown.map(({ pane, ...row }) => (
        <SettingsNavigationRow
          key={pane}
          {...row}
          onClick={() => appStoreActions.openSettingsTarget({ pane, repoId: null })}
        />
      ))}
    </SettingsGroup>
  )
}
