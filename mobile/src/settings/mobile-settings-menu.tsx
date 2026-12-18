import type { LucideIcon } from 'lucide-react-native'
import { ArrowUpRight } from 'lucide-react-native'
import { IconTile, LIST_TILE_INSET } from '../components/icons/IconTile'
import { ListRow } from '../components/list/ListGroup'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { SettingsSection } from './settings-screen-frame'

export type SettingsTileTone = 'blue' | 'indigo' | 'red' | 'orange' | 'green' | 'teal' | 'gray'

export type MobileSettingsMenuItem = {
  id: string
  label: string
  icon: LucideIcon
  tileTone?: SettingsTileTone
  onPress: () => void
  /** The page's current choice, e.g. Dark on Appearance. */
  value?: string
  /** Leaves the app, so the row ends in ↗ instead of a chevron. */
  external?: boolean
}

export function MobileSettingsSection({
  items,
  first = false
}: {
  items: MobileSettingsMenuItem[]
  first?: boolean
}) {
  const colors = useMobileColors()
  const tileColor: Record<SettingsTileTone, string> = {
    blue: colors.tileBlue,
    indigo: colors.tileIndigo,
    red: colors.tileRed,
    orange: colors.tileOrange,
    green: colors.tileGreen,
    teal: colors.tileTeal,
    gray: colors.tileGray
  }
  return (
    <SettingsSection first={first} separatorInset={LIST_TILE_INSET}>
      {items.map(({ id, label, icon: Icon, tileTone = 'gray', onPress, value, external }) => (
        <ListRow
          key={id}
          title={label}
          value={value}
          leading={<IconTile icon={Icon} color={tileColor[tileTone]} />}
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
