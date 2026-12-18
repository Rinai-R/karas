import { useRouter } from 'expo-router'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { MobileSettingsMenu, type MobileSettingsMenuProps } from './mobile-settings-menu'
import { SettingsScreen } from './settings-screen-frame'

export default function SettingsMenuScreen({
  onBack,
  ...menu
}: MobileSettingsMenuProps & { onBack?: () => void }) {
  const t = useMobileTranslation()
  const router = useRouter()
  return (
    <SettingsScreen
      title={t('common.settings', 'Settings')}
      onBack={onBack ?? (() => router.back())}
    >
      <MobileSettingsMenu {...menu} />
    </SettingsScreen>
  )
}
