import {
  Bell,
  CircleHelp,
  Globe,
  Info,
  MessageSquare,
  Mic,
  Shield,
  SquareTerminal,
  SunMoon,
  Wrench
} from 'lucide-react-native'
import type { MobileSettingsMenuItem } from './mobile-settings-menu'
import type { Translate } from '../i18n/mobile-i18n'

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
}): [MobileSettingsMenuItem[], MobileSettingsMenuItem[]] {
  return [
    [
      {
        id: 'appearance',
        label: t('settings.menuItems.appearance', 'Appearance'),
        icon: SunMoon,
        value: appearanceValue,
        onPress: () => push('/appearance-settings')
      },
      {
        id: 'notifications',
        label: t('settings.menuItems.notifications', 'Notifications'),
        icon: Bell,
        onPress: () => push('/notifications')
      },
      {
        id: 'voice',
        label: t('settings.menuItems.voice', 'Voice'),
        icon: Mic,
        onPress: () => push('/voice-settings')
      },
      {
        id: 'nativeChat',
        label: t('settings.menuItems.chat', 'Chat'),
        icon: MessageSquare,
        onPress: () => push('/native-chat-settings')
      },
      {
        id: 'terminal',
        label: t('app.terminalSettings.title', 'Terminal'),
        icon: SquareTerminal,
        onPress: () => push('/terminal-settings')
      },
      {
        id: 'browser',
        label: t('settings.browserSettingsScreen.title', 'Browser'),
        icon: Globe,
        onPress: () => push('/browser-settings')
      }
    ],
    [
      {
        id: 'troubleshoot',
        label: t('settings.menuItems.troubleshooting', 'Troubleshooting'),
        icon: Wrench,
        onPress: () => push('/troubleshoot')
      },
      {
        id: 'privacyPolicy',
        label: t('settings.menuScreen.privacyPolicy', 'Privacy policy'),
        icon: Shield,
        external: true,
        onPress: () =>
          openExternal(
            'https://github.com/Rinai-R/karas/blob/main/docs/site/content/docs/telemetry.mdx'
          )
      },
      {
        id: 'support',
        label: t('settings.menuScreen.support', 'Support'),
        icon: CircleHelp,
        external: true,
        onPress: () => openExternal('https://github.com/Rinai-R/karas/issues')
      },
      {
        id: 'about',
        label: t('settings.menuItems.about', 'About'),
        icon: Info,
        value: aboutValue,
        onPress: () => push('/about')
      }
    ]
  ]
}
