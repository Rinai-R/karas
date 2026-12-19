import { useEffect, useMemo, useState, type RefObject } from 'react'
import { ActivityIndicator, Keyboard, Text, View, type HostInstance } from 'react-native'
import {
  Activity,
  Brain,
  ChevronDown,
  ChevronRight,
  Ellipsis,
  Laptop,
  PanelLeft,
  ShieldCheck,
  SlidersHorizontal
} from 'lucide-react-native'
import { chatPaneKey } from '../../../../src/shared/agent-session/view/chat-pane-address'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../src/shared/execution-host/execution-host'
import { MobileBotAvatar } from '../../bots/MobileBotAvatar'
import { BOT_ITEMS_OPEN_PANE_KEY } from '../../bots/bot-items-page-host'
import { mobileBotAvatarSource } from '../../bots/host-bot-row-facts'
import { botHomeWorktreeId, ensureBotHomeChat } from '../../bots/host-bots-read'
import { botPlaceClient } from '../../bots/use-open-bot-home'
import { MotionPressable } from '../../components/MotionPressable'
import { BotPicker, status } from './BotPicker'
import { GlassSurface } from '../../components/glass/GlassSurface'
import { HostProtocolGate } from '../../components/host-connection/HostProtocolGate'
import { ActionSheetModal } from '../../components/sheets/ActionSheetModal'
import { useMobileTranslation } from '../../i18n/use-mobile-translation'
import { MobileWebShellScreen } from '../../mobile-web-shell/MobileWebShellScreen'
import { shellScreenRoute } from '../../mobile-web-shell/routing/shell-screen-route'
import { useSoftKeyboard } from '../../platform/keyboard/keyboard-occlusion'
import { MOBILE_WEB_PAGE_VERSION_EMBEDDED_BOT_HOME } from '../../transport/web-bundle/mobile-web-bundle-compat'
import { mobileSessionPathname } from '../../session/mobile-session-route'
import { botConversationStyles as sheet } from './bot-conversation-styles'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import type { RpcClient } from '../../transport/rpc/rpc-client-contract'
import type { HomeBotRow } from './home-bot-rows'

export type ConversationBot = Extract<HomeBotRow, { kind: 'bot' }>

type Props = {
  bot: ConversationBot
  target: RefObject<HostInstance | null>
  rows: readonly HomeBotRow[]
  client: RpcClient | null
  bottomInset: number
  onSelect: (bot: ConversationBot) => void
  onDirectory: () => void
  onWorkspace: () => void
  onComputer: () => void
  onOpenPane: (paneKey: string) => void
}

/** One bridge per selected Bot. A new preview, unread count or list order never resets the draft. */
function HomeChat({
  bot,
  client,
  onDirectory,
  onOpenPane
}: Pick<Props, 'bot' | 'client' | 'onDirectory' | 'onOpenPane'>) {
  const t = useMobileTranslation()
  const styles = useThemedStyles(sheet)
  const {
    pairedHostId,
    executionHost,
    bot: { id, chatSessionId }
  } = bot
  const [opened, setOpened] = useState<{ sessionId: string | null; refusal: string | null } | null>(
    null
  )
  const sessionId = chatSessionId || opened?.sessionId
  useEffect(() => {
    if (!client || sessionId || opened) {
      return
    }
    let active = true
    void ensureBotHomeChat(botPlaceClient(client, { pairedHostId, executionHost }), id).then(
      (result) => {
        if (active) {
          setOpened(result)
        }
      }
    )
    return () => {
      active = false
    }
  }, [client, id, pairedHostId, executionHost, sessionId, opened])
  const worktree = botHomeWorktreeId(bot.bot)
  const route = useMemo(
    () =>
      sessionId &&
      shellScreenRoute({
        pathname: mobileSessionPathname(pairedHostId, worktree),
        params: {
          botHome: '1',
          standalone: '1',
          paneKey: chatPaneKey(sessionId),
          ...(executionHost === LOCAL_EXECUTION_HOST_ID ? {} : { executionHost })
        }
      }),
    [pairedHostId, worktree, executionHost, sessionId]
  )
  if (sessionId && route) {
    return (
      <MobileWebShellScreen
        key={sessionId}
        hostId={pairedHostId}
        route={route}
        minimumPage={{
          version: MOBILE_WEB_PAGE_VERSION_EMBEDDED_BOT_HOME,
          fallback: (
            <View style={styles.empty}>
              <Text style={styles.preview}>
                {t('home.conversation.update', 'Update the desktop app to use the new bot home.')}
              </Text>
              <MotionPressable
                accessibilityRole="button"
                onPress={() => onOpenPane(chatPaneKey(sessionId))}
                style={styles.directory}
              >
                <Text style={styles.name}>{t('home.conversation.open', 'Open conversation')}</Text>
                <ChevronRight size={16} color={styles.preview.color} />
              </MotionPressable>
            </View>
          )
        }}
      />
    )
  }
  return (
    <View style={styles.empty}>
      {opened || sessionId ? (
        <>
          <Text style={styles.preview}>
            {opened?.refusal ||
              t('home.conversation.unavailable', 'Unable to open this conversation.')}
          </Text>
          <MotionPressable
            accessibilityRole="button"
            onPress={sessionId ? onDirectory : () => setOpened(null)}
            style={styles.directory}
          >
            <Text style={styles.name}>
              {sessionId
                ? t('home.conversation.all', 'All bots and groups')
                : t('common.retry', 'Retry')}
            </Text>
          </MotionPressable>
        </>
      ) : (
        <ActivityIndicator />
      )}
    </View>
  )
}

export function BotConversation(props: Props) {
  const { bot, onWorkspace, onOpenPane, target } = props
  const styles = useThemedStyles(sheet)
  const colors = useMobileColors()
  const t = useMobileTranslation()
  const [menu, setMenu] = useState<'switch' | 'more' | null>(null)
  const keyboard = useSoftKeyboard().visible
  const open = (choice: 'switch' | 'more') => {
    Keyboard.dismiss()
    setMenu(choice)
  }
  const close = () => setMenu(null)
  const running = bot.workers?.working ?? 0
  const workerApprovals = bot.workers?.permission ?? 0
  const signal =
    bot.needsYou > 0
      ? colors.agentQuestion
      : running || bot.dot === 'working'
        ? colors.agentDone
        : colors.textMuted
  return (
    <View style={[styles.fill, { paddingBottom: keyboard ? 0 : props.bottomInset }]}>
      <View style={styles.header}>
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={t('home.conversation.workspace', 'Workspace')}
          onPress={() => {
            Keyboard.dismiss()
            onWorkspace()
          }}
          hitSlop={3}
        >
          <GlassSurface target={target} radius={22} style={styles.circle}>
            <PanelLeft size={20} strokeWidth={1.7} color={colors.textPrimary} />
            {workerApprovals > 0 && <View style={[styles.badge, { backgroundColor: signal }]} />}
          </GlassSurface>
        </MotionPressable>
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={`${bot.title}, ${status(bot, t)}`}
          accessibilityHint={t('home.conversation.switch', 'Switch bot')}
          style={styles.middle}
          onPress={() => open('switch')}
        >
          <GlassSurface target={target} radius={22} style={styles.pill}>
            <View>
              <MobileBotAvatar
                avatar={mobileBotAvatarSource(bot.bot, bot.computerKey)}
                size={28}
                circular
              />
              <View style={[styles.dot, { backgroundColor: signal }]} />
            </View>
            <Text numberOfLines={1} style={styles.title}>
              {bot.title}
            </Text>
            <ChevronDown size={15} color={colors.textSecondary} />
          </GlassSurface>
        </MotionPressable>
        <MotionPressable
          accessibilityRole="button"
          accessibilityLabel={t('home.conversation.more', 'Bot actions')}
          onPress={() => open('more')}
          hitSlop={3}
        >
          <GlassSurface target={target} radius={22} style={styles.circle}>
            <Ellipsis size={21} color={colors.textPrimary} />
          </GlassSurface>
        </MotionPressable>
      </View>
      {!keyboard && (running > 0 || bot.needsYou > 0) && (
        <MotionPressable
          accessibilityRole="button"
          style={styles.activity}
          onPress={
            bot.needsYou > workerApprovals ? () => onOpenPane(BOT_ITEMS_OPEN_PANE_KEY) : onWorkspace
          }
        >
          <View style={styles.activityPill}>
            <Activity size={15} color={colors.textSecondary} />
            <Text numberOfLines={1} style={styles.activityText}>
              {status(bot, t)}
              {bot.preview ? <Text style={styles.meta}>{` · ${bot.preview}`}</Text> : null}
            </Text>
            <ChevronRight size={14} color={colors.textSecondary} />
          </View>
        </MotionPressable>
      )}
      <HostProtocolGate hostId={bot.pairedHostId}>
        <HomeChat
          bot={bot}
          client={props.client}
          onDirectory={props.onDirectory}
          onOpenPane={onOpenPane}
        />
      </HostProtocolGate>
      <BotPicker {...props} visible={menu === 'switch'} onClose={close} />
      <ActionSheetModal
        visible={menu === 'more'}
        title={bot.title}
        onClose={close}
        actions={[
          {
            label: t('home.conversation.settings', 'Bot settings'),
            icon: SlidersHorizontal,
            navigates: true,
            closeBeforePress: true,
            onPress: () => onOpenPane('bot-settings')
          },
          {
            label: t('home.conversation.memory', 'Memory'),
            icon: Brain,
            navigates: true,
            closeBeforePress: true,
            onPress: () => onOpenPane('bot-memory')
          },
          {
            label: t('bots.settings.permissions', 'Permissions'),
            icon: ShieldCheck,
            navigates: true,
            closeBeforePress: true,
            onPress: () => onOpenPane('bot-permissions')
          },
          {
            label: bot.hostLabel,
            icon: Laptop,
            navigates: true,
            closeBeforePress: true,
            onPress: props.onComputer
          }
        ]}
      />
    </View>
  )
}
