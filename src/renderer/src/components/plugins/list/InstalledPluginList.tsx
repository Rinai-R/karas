import { BadgeCheck } from 'lucide-react'
import { useTranslate } from '@/i18n/use-translate'
import { pluginDisplayText } from '../../../../../shared/plugins/plugin-display-text'
import {
  SettingsGroup,
  SETTINGS_GROUP_ROW_BLEED_CLASS
} from '../../settings/section-layout/SettingsGroup'
import { cn } from '@/lib/class-names'
import { Badge } from '../../ui/badge'
import { InstalledPluginActions } from '../catalog/PluginCardAction'
import { pluginDisplayPublisher } from '../presentation/plugin-author'
import { pluginOfficialLabel } from '../presentation/plugin-official-label'
import { PluginChips } from './PluginChips'
import { installedPluginControls, type InstalledRowHandlers } from './PluginManagerRows'
import { PluginRowArt } from './PluginRowArt'
import type { PluginListEntry } from './plugin-list-entries'

export function InstalledPluginList({
  entries,
  label,
  showHeading,
  description,
  handlers,
  busyPluginKeys
}: {
  entries: readonly PluginListEntry[]
  label: string
  showHeading: boolean
  description?: string
  handlers: InstalledRowHandlers
  busyPluginKeys: ReadonlySet<string>
}): React.JSX.Element | null {
  const t = useTranslate()
  if (!entries.length) {
    return null
  }
  return (
    <SettingsGroup title={showHeading ? label : undefined} description={description}>
      <ul className="divide-y divide-border" aria-label={label}>
        {entries.map((entry) => {
          const { pluginKey, installed, name } = entry
          if (!installed) {
            return null
          }
          const controls = installedPluginControls(
            installed,
            entry,
            {
              busy: busyPluginKeys.has(pluginKey),
              canCheckUpdate: entry.updatable,
              handlers
            },
            t
          )
          const publisher = pluginDisplayPublisher(entry, t)
          return (
            <li
              key={pluginKey}
              data-plugin-key={pluginKey}
              className={cn(
                SETTINGS_GROUP_ROW_BLEED_CLASS,
                'relative flex flex-wrap items-center gap-x-3 gap-y-1 py-3 hover:bg-accent'
              )}
            >
              <div className="flex min-w-0 flex-1 basis-56 items-center gap-3">
                <PluginRowArt entry={entry} />
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-x-1.5 gap-y-1">
                    <button
                      type="button"
                      data-plugin-row-name=""
                      className="text-left text-sm font-medium wrap-anywhere outline-none after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-ring"
                      aria-label={[name, publisher, controls.statusText].filter(Boolean).join(', ')}
                      onClick={() => handlers.onOpen(pluginKey)}
                    >
                      {name}
                    </button>
                    {entry.official ? (
                      <BadgeCheck
                        className="plugin-security-chrome size-3.5 shrink-0 text-muted-foreground"
                        role="img"
                        aria-label={pluginOfficialLabel(t)}
                      />
                    ) : null}
                    {installed.execution === 'trusted-worker' || installed.hasWorker ? (
                      <Badge variant="hostContext">
                        {t('auto.components.settings.pluginConsentCopy.fullAccess', 'Full access')}
                      </Badge>
                    ) : null}
                    <PluginChips entry={entry} />
                    {installed.requiredByTeam ? (
                      <Badge variant="hostContext">{controls.status}</Badge>
                    ) : null}
                  </div>
                  <p
                    data-tone={controls.tone}
                    className="mt-0.5 text-settings-detail wrap-anywhere text-muted-foreground data-[tone=destructive]:text-destructive"
                  >
                    {controls.tone === 'destructive'
                      ? controls.description
                      : [publisher, pluginDisplayText(entry.description ?? '', entry.official, t)]
                          .filter(Boolean)
                          .join(' · ')}
                  </p>
                </div>
              </div>
              <div className="relative ml-auto flex max-w-full flex-wrap items-center justify-end gap-1.5">
                <InstalledPluginActions entry={entry} controls={controls} />
              </div>
            </li>
          )
        })}
      </ul>
    </SettingsGroup>
  )
}
