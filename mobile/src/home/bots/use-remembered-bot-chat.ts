import AsyncStorage from '@react-native-async-storage/async-storage'
import { useCallback, useEffect, useState } from 'react'
import type { ConversationBot } from './BotConversation'
import type { HomeBots } from './home-bot-rows'

const BOT_KEY = 'home.lastOpenedBot'

/** A remembered terminal never starts on mount. Opening it requires an explicit tap. */
export function useRememberedBotChat(bots: HomeBots) {
  const [lastKey, setLastKey] = useState<string | null>()
  useEffect(() => {
    void AsyncStorage.getItem(BOT_KEY)
      .catch(() => null)
      .then((key) => setLastKey((current) => (current === undefined ? key : current)))
  }, [])
  const rememberChat = useCallback((key: string) => {
    setLastKey(key)
    void AsyncStorage.setItem(BOT_KEY, key).catch(() => undefined)
  }, [])
  const remembered = bots.rows.find(
    (row): row is ConversationBot => row.kind === 'bot' && row.key === lastKey
  )
  // Pin the first live choice. Resorting by unread count must never redirect the composer.
  const fallback =
    !remembered && lastKey !== undefined && (!lastKey || !bots.awaiting)
      ? bots.rows.find(
          (row): row is ConversationBot =>
            row.kind === 'bot' &&
            (row.bot.surface ?? 'chat') === 'chat' &&
            !!row.dot &&
            !row.offline
        )
      : undefined
  useEffect(() => {
    if (fallback) {
      setLastKey(fallback.key)
    }
  }, [fallback])
  // Keep the same document across a transport gap, even when its live dot is gone.
  const last = remembered ?? fallback
  const conversation =
    last && (last.bot.surface ?? 'chat') === 'chat' && (last.dot || last.bot.chatSessionId)
      ? last
      : null
  return { conversation, rememberChat, botIcon: last?.bot.tabIcon }
}
