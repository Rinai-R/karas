import {
  Bell,
  Globe,
  Info,
  LifeBuoy,
  MessageSquare,
  Mic,
  Shield,
  SunMoon,
  Terminal,
  Wrench
} from 'lucide-react-native'
import type { MobileSettingsMenuItem } from './mobile-settings-menu'
import type { Translate } from '../i18n/mobile-i18n'

/** Settings' rows in three groups: how the app looks and sounds, its surfaces, then help. */
export function mobileSettingsMenuGroups({
  push,
  openExternal,
  appearanceValue,
  aboutValue,
  t
}: {
  push: (route: string) => void
  openExternal: (url: string) => void
  appearanceValue?: string
  aboutValue?: string
  t: Translate
}): [MobileSettingsMenuItem[], MobileSettingsMenuItem[], MobileSettingsMenuItem[]] {
  return [
    [
      {
        id: 'appearance',
        label: t('settings.menuItems.appearance', 'Appearance'),
        icon: SunMoon,
        tileTone: 'indigo',
        value: appearanceValue,
        onPress: () => push('/appearance-settings')
      },
      {
        id: 'notifications',
        label: t('settings.menuItems.notifications', 'Notifications'),
        icon: Bell,
        tileTone: 'red',
        onPress: () => push('/notifications')
      },
      {
        id: 'voice',
        label: t('settings.menuItems.voice', 'Voice'),
        icon: Mic,
        tileTone: 'orange',
        onPress: () => push('/voice-settings')
      }
    ],
    [
      {
        id: 'terminal',
        label: t('settings.menuItems.terminal', 'Terminal'),
        icon: Terminal,
        tileTone: 'gray',
        onPress: () => push('/terminal-settings')
      },
      {
        id: 'nativeChat',
        label: t('settings.menuItems.chat', 'Chat'),
        icon: MessageSquare,
        tileTone: 'blue',
        onPress: () => push('/native-chat-settings')
      },
      {
        id: 'browser',
        label: t('settings.menuItems.browser', 'Browser'),
        icon: Globe,
        tileTone: 'teal',
        onPress: () => push('/browser-settings')
      }
    ],
    [
      {
        id: 'troubleshoot',
        label: t('settings.menuItems.troubleshooting', 'Troubleshooting'),
        icon: Wrench,
        tileTone: 'orange',
        onPress: () => push('/troubleshoot')
      },
      {
        id: 'about',
        label: t('settings.menuItems.about', 'About'),
        icon: Info,
        tileTone: 'gray',
        value: aboutValue,
        onPress: () => push('/about')
      },
      {
        id: 'privacyPolicy',
        label: t('settings.menuScreen.privacyPolicy', 'Privacy policy'),
        icon: Shield,
        tileTone: 'blue',
        external: true,
        onPress: () => openExternal('https://orca.dev/privacy')
      },
      {
        id: 'support',
        label: t('settings.menuScreen.support', 'Support'),
        icon: LifeBuoy,
        tileTone: 'green',
        external: true,
        onPress: () => openExternal('https://github.com/stablyai/orca/issues')
      }
    ]
  ]
}
