import type { BotRef } from '@/lib/bot-hosts'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../../shared/execution-host/execution-host'

export const BOTS_SETTINGS_SECTION_ID = 'bots'
export const BOT_TRIGGERS_SECTION_ID = 'bot-triggers'

const BOT_SECTION_PREFIX = 'bot-'

/** Preserve local deep links and distinguish copies on other computers. */
export function botSettingsTargetId(bot: BotRef): string {
  return bot.hostId === LOCAL_EXECUTION_HOST_ID
    ? bot.id
    : `${encodeURIComponent(bot.hostId)}:${bot.id}`
}

export function botSettingsSectionId(botId: string): string {
  return `${BOT_SECTION_PREFIX}${botId}`
}

export function botIdFromSettingsSectionId(sectionId: string): string | null {
  if (sectionId === BOT_TRIGGERS_SECTION_ID) {
    return null
  }
  return sectionId.startsWith(BOT_SECTION_PREFIX)
    ? sectionId.slice(BOT_SECTION_PREFIX.length)
    : null
}

/** Bots and each bot's page act on every computer at once, so they take no computer picker. */
export function isBotsSettingsSection(sectionId: string): boolean {
  return sectionId === BOTS_SETTINGS_SECTION_ID || botIdFromSettingsSectionId(sectionId) !== null
}

/** Where a bot's section id opens Settings: its page under Bots; null for any other section. */
export function botSettingsTargetFromSectionId(
  sectionId: string
): { pane: 'bots'; repoId: null; sectionId: string } | null {
  const botId = botIdFromSettingsSectionId(sectionId)
  return botId === null ? null : { pane: 'bots', repoId: null, sectionId: botId }
}
