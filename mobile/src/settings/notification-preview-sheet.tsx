import { useEffect, useRef, useState } from 'react'
import { ActivityIndicator, Text, View } from 'react-native'
import { getPresentedNotificationsAsync } from 'expo-notifications'
import { Bell, MessageSquare, Monitor } from 'lucide-react-native'
import { BottomDrawer } from '../components/bottom-drawer/BottomDrawer'
import { ListGroup, ListRow } from '../components/list/ListGroup'
import { SheetHeader } from '../components/nav-bar/SheetHeader'
import { loadHostCatalog } from '../host-catalog/host-store'
import { formatEventTime } from '../i18n/event-time-format'
import { intlLocaleFor } from '../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../i18n/use-mobile-translation'
import { wasPushDismissed } from '../notifications/dismissal/push-dismissal-watermarks'
import { pushNotificationRouteData } from '../notifications/foreground-delivery/push-receive'
import {
  getNotificationNavigationTarget,
  type NotificationNavigationTarget
} from '../notifications/navigation/notification-routing'
import { useOpenNotificationRoute } from '../notifications/navigation/use-open-notification-route'
import { readNativeNotificationData } from '../notifications/payload-identity/native-notification-data'
import { readOrcaPushPayload } from '../notifications/payload-identity/push-payload'
import { spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import { SettingsNote } from './settings-screen-frame'

type AlertPreview = {
  date: number
  title: string | null
  body: string | null
  hostName: string
  target: NotificationNavigationTarget
}

// Only the live conversation can verify that a request is still open and accept a decision.
async function latestAlert(): Promise<AlertPreview | null> {
  const [notifications, hosts] = await Promise.all([
    getPresentedNotificationsAsync(),
    loadHostCatalog()
  ])
  for (const { request, date } of notifications.sort((a, b) => b.date - a.date)) {
    const { title, body } = request.content
    const data = readNativeNotificationData(request)
    const payload = readOrcaPushPayload(data)
    if (!payload || payload.kind === 'dismiss' || (!title && !body)) {
      continue
    }
    // Require a paired fingerprint for both remote alerts and the local socket fallback.
    const target = getNotificationNavigationTarget(pushNotificationRouteData(data, hosts, true))
    if (!target) {
      continue
    }
    const host = hosts.find((entry) => entry.id === target.hostId)
    if (host?.credentialStatus !== 'ready' || (await wasPushDismissed(payload))) {
      continue
    }
    return { date, title, body, hostName: host.name, target }
  }
  return null
}

export function NotificationPreviewSheet({
  visible,
  onClose
}: {
  visible: boolean
  onClose: () => void
}) {
  const t = useMobileTranslation()
  const open = useOpenNotificationRoute()
  const destination = useRef<NotificationNavigationTarget | null>(null)
  return (
    <BottomDrawer
      visible={visible}
      contentScrollable
      onClose={onClose}
      onAfterClose={() => {
        const target = destination.current
        destination.current = null
        if (target) {
          open(target)
        }
      }}
    >
      <SheetHeader
        title={t('settings.notificationPreview.title', 'Notification preview')}
        onClose={onClose}
      />
      <PreviewContent
        onOpen={(target) => {
          destination.current = target
          onClose()
        }}
      />
    </BottomDrawer>
  )
}

function PreviewContent({ onOpen }: { onOpen: (target: NotificationNavigationTarget) => void }) {
  const t = useMobileTranslation()
  const locale = intlLocaleFor(useMobileUiLocale())
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const [alert, setAlert] = useState<AlertPreview | null | 'error'>()
  useEffect(() => {
    let current = true
    void latestAlert().then(
      (value) => current && setAlert(value),
      () => current && setAlert('error')
    )
    return () => {
      current = false
    }
  }, [])
  if (alert === undefined) {
    return <ActivityIndicator style={styles.content} color={colors.textSecondary} />
  }
  if (alert === 'error') {
    return (
      <SettingsNote error>
        {t('settings.notificationPreview.failed', 'Could not load notifications. Try again.')}
      </SettingsNote>
    )
  }
  if (!alert) {
    return (
      <SettingsNote>
        {t('settings.notificationPreview.empty', 'No active alerts from paired computers.')}
      </SettingsNote>
    )
  }
  const conversation = alert.target.sessionTarget !== null
  const Icon = conversation ? MessageSquare : Monitor
  return (
    <ListGroup>
      <View key="alert" style={styles.content}>
        <View style={styles.header}>
          <Bell size={16} color={colors.textSecondary} />
          <Text style={styles.host} numberOfLines={1}>
            {alert.hostName}
          </Text>
          <Text style={styles.time}>{formatEventTime(alert.date, locale)}</Text>
        </View>
        {alert.title ? <Text style={styles.title}>{alert.title}</Text> : null}
        {alert.body ? <Text style={styles.body}>{alert.body}</Text> : null}
      </View>
      <ListRow
        key="open"
        leading={<Icon size={18} color={colors.textPrimary} />}
        title={
          conversation
            ? t('settings.notificationPreview.conversation', 'View conversation')
            : t('settings.notificationPreview.computer', 'View computer')
        }
        wrapTitle
        navigates
        onPress={() => onOpen(alert.target)}
      />
    </ListGroup>
  )
}

const stylesSheet = themedStyleSheet((colors) => ({
  content: { padding: spacing.lg, gap: spacing.sm },
  header: { flexDirection: 'row', alignItems: 'center', gap: spacing.sm, marginBottom: spacing.xs },
  host: { ...type.meta, flex: 1, color: colors.textSecondary },
  time: { ...type.meta, color: colors.textMuted },
  title: { ...type.button, color: colors.textPrimary },
  body: { ...type.body, color: colors.textPrimary }
}))
