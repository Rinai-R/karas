import type { ReactNode } from 'react'
import type { LucideIcon } from 'lucide-react-native'
import { ArrowUpRight } from 'lucide-react-native'
import { IconWell, LIST_WELL_INSET } from '../components/icons/IconWell'
import { ListRow } from '../components/list/ListGroup'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useMobileAppearancePreference } from '../theme/mobile-appearance'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { appearanceOptions } from './appearance-settings-screen'
import { mobileSettingsMenuGroups } from './mobile-settings-menu-items'
import { SettingsSection } from './settings-screen-frame'

export type MobileSettingsMenuItem = {
  id: string
  label: string
  icon: LucideIcon
  onPress: () => void
  /** The page's current choice, e.g. Dark on Appearance. */
  value?: string
  /** Leaves the app, so the row ends in ↗ instead of a chevron. */
  external?: boolean
}

export type MobileSettingsMenuProps = {
  push: (route: string) => void
  openExternal: (url: string) => Promise<unknown>
  aboutValue?: string
  children?: ReactNode
}

export function MobileSettingsMenu({
  push,
  openExternal,
  aboutValue,
  children
}: MobileSettingsMenuProps) {
  const t = useMobileTranslation()
  const preference = useMobileAppearancePreference()
  const [general, system] = mobileSettingsMenuGroups({
    push,
    openExternal: (url) => void openExternal(url),
    appearanceValue: appearanceOptions(t).find((option) => option.value === preference)?.label,
    aboutValue,
    t
  })
  return (
    <>
      <MobileSettingsSection
        first
        title={t('settings.sections.general', 'Appearance & interaction')}
        items={general}
      />
      {children}
      <MobileSettingsSection title={t('settings.sections.system', 'System')} items={system} />
    </>
  )
}

function MobileSettingsSection({
  items,
  title,
  first = false
}: {
  items: MobileSettingsMenuItem[]
  title: string
  first?: boolean
}) {
  const colors = useMobileColors()
  return (
    <SettingsSection title={title} first={first} separatorInset={LIST_WELL_INSET}>
      {items.map(({ id, label, icon: Icon, onPress, value, external }) => (
        <ListRow
          key={id}
          title={label}
          emphasis="content"
          wrapTitle
          accessibilityRole={external ? 'link' : 'button'}
          value={value}
          leading={<IconWell icon={Icon} />}
          navigates={!external}
          accessory={
            external ? (
              <ArrowUpRight size={15} color={colors.textMuted} strokeWidth={2.2} />
            ) : undefined
          }
          onPress={onPress}
        />
      ))}
    </SettingsSection>
  )
}
