import { Linking, Animated as ScrollAnimated } from 'react-native'
import { useRouter } from 'expo-router'
import { installedAppVersion, useAppUpdateState } from '../../app-update/app-update-runtime'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { useResponsiveLayout } from '../../layout/responsive-layout'
import { MobileSettingsMenu } from '../../settings/mobile-settings-menu'
import { PendingCredentialCleanupCard } from '../../settings/pending-credential-cleanup-card'
import { layout, spacing } from '../../theme/mobile-theme'
import { MobileHomeTabHeader, useMobileHomeTabTitle } from './MobileHomeTabHeader'

/** Settings as a top-level Home tab: same grouped sections as /settings, with Home's large header and tab-bar clearance. */
export function MobileHomeSettingsTab(props: { bottomInset: number }) {
  const router = useRouter()
  const t = useMobileTranslation()
  const { isWideLayout, contentMaxWidth } = useResponsiveLayout()
  const tabTitle = useMobileHomeTabTitle()
  const update = useAppUpdateState()
  const aboutValue = update.available
    ? t('settings.menuItems.updateAvailable', 'Update available')
    : (installedAppVersion ?? undefined)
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
      <ScrollAnimated.ScrollView
        {...tabTitle.scrollProps}
        contentContainerStyle={contentStyle}
        showsVerticalScrollIndicator={false}
      >
        <MobileSettingsMenu
          push={(route) => router.push(route)}
          openExternal={(url) => Linking.openURL(url)}
          aboutValue={aboutValue}
        >
          <PendingCredentialCleanupCard />
        </MobileSettingsMenu>
      </ScrollAnimated.ScrollView>
    </>
  )
}
