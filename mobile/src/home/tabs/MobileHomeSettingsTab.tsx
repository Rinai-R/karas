import { Linking, Animated as ScrollAnimated } from 'react-native'
import { useRouter } from 'expo-router'
import { installedAppVersion, useAppUpdateState } from '../../app-update/app-update-runtime'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../../layout/responsive-layout'
import { appearanceOptions } from '../../settings/appearance-settings-screen'
import { MobileSettingsSection } from '../../settings/mobile-settings-menu'
import { mobileSettingsMenuGroups } from '../../settings/mobile-settings-menu-items'
import { PendingCredentialCleanupCard } from '../../settings/pending-credential-cleanup-card'
import { layout, spacing } from '../../theme/mobile-theme'
import { useMobileAppearancePreference } from '../../theme/mobile-appearance'
import { MobileHomeTabHeader, useMobileHomeTabTitle } from './MobileHomeTabHeader'

/** Settings as a top-level Home tab: same grouped sections as /settings, with Home's large header and tab-bar clearance. */
export function MobileHomeSettingsTab(props: { bottomInset: number }) {
  const router = useRouter()
  const t = useMobileTranslation()
  const { isWideLayout, contentMaxWidth } = useResponsiveLayout()
  const tabTitle = useMobileHomeTabTitle()
  const preference = useMobileAppearancePreference()
  const update = useAppUpdateState()
  const aboutValue = update.available
    ? t('settings.menuItems.updateAvailable', 'Update available')
    : (installedAppVersion ?? undefined)
  const [looks, surfaces, help] = mobileSettingsMenuGroups({
    push: (route) => router.push(route),
    openExternal: (url) => void Linking.openURL(url),
    appearanceValue: appearanceOptions(t).find((option) => option.value === preference)?.label,
    aboutValue,
    t
  })
  const contentStyle = [
    {
      paddingHorizontal: layout.screenInset,
      paddingTop: spacing.xs,
      paddingBottom: props.bottomInset
    },
    isWideLayout && {
      maxWidth: contentMaxWidth,
      width: '100%' as const,
      alignSelf: 'center' as const
    }
  ]
  return (
    <>
      <MobileHomeTabHeader large title={t('common.settings', 'Settings')} tabTitle={tabTitle} />
      <ScrollAnimated.ScrollView {...tabTitle.scrollProps} contentContainerStyle={contentStyle}>
        <MobileSettingsSection
          first
          title={t('settings.sections.general', 'Appearance & interaction')}
          items={looks}
        />
        <MobileSettingsSection
          title={t('settings.sections.workspace', 'Workspace')}
          items={surfaces}
        />
        <PendingCredentialCleanupCard />
        <MobileSettingsSection title={t('settings.sections.system', 'System')} items={help} />
      </ScrollAnimated.ScrollView>
    </>
  )
}
