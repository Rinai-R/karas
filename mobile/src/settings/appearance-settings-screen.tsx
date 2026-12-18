import { useRouter } from 'expo-router'
import { Moon, Sun, SunMoon, type LucideIcon } from 'lucide-react-native'
import { IconWell, LIST_WELL_INSET } from '../components/icons/IconWell'
import { ListRow } from '../components/list/ListGroup'
import {
  setMobileAppearancePreference,
  useMobileAppearancePreference,
  type MobileAppearancePreference
} from '../theme/mobile-appearance'
import type { Translate } from '../i18n/mobile-i18n'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { SettingsScreen, SettingsSection } from './settings-screen-frame'
import { UiLanguageSettingsSection } from './ui-language-settings-section'

export function appearanceOptions(
  t: Translate
): { value: MobileAppearancePreference; label: string; icon: LucideIcon }[] {
  return [
    { value: 'system', label: t('settings.appearance.theme.system', 'System'), icon: SunMoon },
    { value: 'light', label: t('settings.appearance.theme.light', 'Light'), icon: Sun },
    { value: 'dark', label: t('settings.appearance.theme.dark', 'Dark'), icon: Moon }
  ]
}

export default function AppearanceSettingsScreen() {
  const t = useMobileTranslation()
  const router = useRouter()
  const preference = useMobileAppearancePreference()

  return (
    <SettingsScreen
      title={t('settings.appearance.title', 'Appearance')}
      onBack={() => router.back()}
    >
      <SettingsSection
        first
        radioGroup
        separatorInset={LIST_WELL_INSET}
        title={t('settings.appearance.theme.heading', 'Theme')}
        footer={t(
          'settings.appearance.theme.description',
          'System follows this device’s light or dark setting.'
        )}
      >
        {appearanceOptions(t).map(({ value, label, icon }) => (
          <ListRow
            key={value}
            title={label}
            leading={<IconWell icon={icon} />}
            wrapTitle
            selected={preference === value}
            onPress={() => {
              void setMobileAppearancePreference(value).catch(() => {})
            }}
          />
        ))}
      </SettingsSection>

      <UiLanguageSettingsSection />
    </SettingsScreen>
  )
}
