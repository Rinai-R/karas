import { getLocales, useLocales } from 'expo-localization'
import { getSettings, useSettings } from './settings'

const isChinese = (locales: { languageCode: string | null }[]): boolean => locales[0]?.languageCode === 'zh'

/** Whether the phone is in Chinese, which can change while the app runs. */
let chinesePhone = isChinese(getLocales())

const speaksChinese = (): boolean => {
  const { language } = getSettings()
  return language ? language === 'zh' : chinesePhone
}

export function tr(en: string, chinese: string): string {
  return speaksChinese() ? chinese : en
}

/** Whether the app is in Chinese. Only for the root, which has everything drawn again. */
export function useChinese(): boolean {
  chinesePhone = isChinese(useLocales())
  useSettings()
  return speaksChinese()
}

/** How long ago this was, in few letters. */
export function ago(at: number, now = Date.now()): string {
  if (!at) {
    return ''
  }
  const minutes = Math.floor((now - at) / 60_000)
  if (minutes < 1) {
    return tr('now', '刚刚')
  }
  if (minutes < 60) {
    return tr(`${minutes}m`, `${minutes} 分钟`)
  }
  const hours = Math.floor(minutes / 60)
  if (hours < 24) {
    return tr(`${hours}h`, `${hours} 小时`)
  }
  const days = Math.floor(hours / 24)
  if (days < 7) {
    return days === 1 ? tr('1d', '昨天') : tr(`${days}d`, `${days} 天`)
  }
  const date = new Date(at)
  return tr(`${date.getMonth() + 1}/${date.getDate()}`, `${date.getMonth() + 1}月${date.getDate()}日`)
}

/** The time of day, with the date if it isn't today's. */
export function clock(at: number | string): string {
  const date = new Date(at)
  if (!at || Number.isNaN(date.getTime())) {
    return ''
  }
  const time = `${date.getHours()}:${String(date.getMinutes()).padStart(2, '0')}`
  const day = `${date.getMonth() + 1}/${date.getDate()}`
  return date.toDateString() === new Date().toDateString() ? time : `${day} ${time}`
}

/** How long something took. */
export function lasted(ms: number): string {
  const seconds = Math.max(0, Math.round(ms / 1000))
  const [m, s] = [Math.floor(seconds / 60), seconds % 60]
  if (!m) {
    return tr(`${s}s`, `${s} 秒`)
  }
  return tr(`${m}m ${s}s`, `${m} 分 ${s} 秒`)
}

export function agentName(agent: string): string {
  const names: Record<string, string> = {
    omp: 'omp',
    claude: 'Claude',
    codex: 'Codex',
    opencode: 'OpenCode',
    pi: 'pi',
    grok: 'Grok',
    amp: 'Amp'
  }
  return names[agent] ?? agent
}
