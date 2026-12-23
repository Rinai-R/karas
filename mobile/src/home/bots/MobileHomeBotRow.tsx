import { memo, useMemo } from 'react'
import { Users } from 'lucide-react-native'
import { botHomeWorktreeId } from '../../bots/host-bots-read'
import { mobileBotRowLimitAndPane } from '../../bots/mobile-bot-row-line'
import { useMobileBotUsageLimitStop } from '../../bots/use-mobile-bot-usage-limit-stop'
import { useSharedNowSnapshot } from '../../hooks/use-now'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../src/shared/execution-host/execution-host'
import { mobileBotAvatarSource } from '../../bots/host-bot-row-facts'
import { MobileBotFaceStack } from '../../bots/MobileBotFaceStack'
import { MobileBotRowView } from '../../bots/MobileBotHomeRow'
import {
  MobileBotNeedsYouCount,
  MobileBotRowAvatar,
  MobileBotRowStatus
} from '../../bots/MobileBotRowBadges'
import { intlLocaleFor } from '../../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../../i18n/use-mobile-translation'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import type { HomeBotRow } from './home-bot-rows'

const keepNow = (now: number): number => now
const noClock = (): number => 0

/** A bot or room on Home: the computer's Bots row. */
export const MobileHomeBotRow = memo(function MobileHomeBotRow(props: {
  row: HomeBotRow
  /** It sits on a grouped panel, which its status ring matches. */
  grouped?: boolean
  /** Another row in its list has the same name on another computer, so its line names its own. */
  nameComputer?: boolean
  onOpen: (row: HomeBotRow, paneKey?: string) => void
}) {
  const colors = useMobileColors()
  const t = useMobileTranslation()
  const intlLocale = intlLocaleFor(useMobileUiLocale())
  const { row } = props
  const surface = props.grouped ? colors.sheetGroup : undefined
  // A kept row (no dot) isn't live, and a server's sessions aren't on its paired computer's feed.
  const live =
    row.kind === 'bot' &&
    row.bot.surface !== 'tui' &&
    row.dot !== null &&
    row.executionHost === LOCAL_EXECUTION_HOST_ID
  // Only a live row's stop can end, so only it redraws on the clock.
  const now = useSharedNowSnapshot(60_000, live ? keepNow : noClock)
  const homeId = row.kind === 'bot' ? botHomeWorktreeId(row.bot) : null
  const workspaceIds = useMemo(() => (homeId ? [homeId] : []), [homeId])
  const stop = useMobileBotUsageLimitStop(live ? row.pairedHostId : null, workspaceIds, now)
  const { limitText, previewPaneKey } =
    row.kind === 'bot'
      ? mobileBotRowLimitAndPane(
          stop,
          row.line,
          { dot: row.dot, chatSessionId: row.bot.chatSessionId },
          now,
          t,
          intlLocale,
          { asking: row.asking }
        )
      : { limitText: null, previewPaneKey: undefined }
  const working = row.kind === 'bot' ? (row.workers?.working ?? 0) : 0
  return (
    <MobileBotRowView
      avatar={
        row.kind === 'shared' ? (
          <MobileBotRowAvatar avatar={row.avatar} dot={row.dot} surface={surface} />
        ) : row.kind === 'bot' ? (
          <MobileBotRowAvatar
            avatar={mobileBotAvatarSource(row.bot, row.computerKey)}
            dot={row.dot}
            stopped={limitText !== null}
            surface={surface}
          />
        ) : (
          <>
            <MobileBotFaceStack faces={row.faces} ringColor={surface} />
            <MobileBotRowStatus dot={row.dot} surface={surface} />
          </>
        )
      }
      title={row.title}
      unread={row.unread}
      preview={
        // A shared agent's row names no computer: it runs on its owner's.
        props.nameComputer && row.kind !== 'shared'
          ? [row.hostLabel, limitText ?? row.preview].filter(Boolean).join(' · ')
          : (limitText ?? row.preview)
      }
      asking={limitText === null && row.kind === 'bot' && row.asking}
      age={row.age}
      meta={
        working > 0
          ? t('home.bots.workersWorking', '{{count}} workers working', {
              count: working,
              defaultValue_one: '{{count}} worker working'
            })
          : null
      }
      dimmed={row.offline === true || (row.kind === 'bot' && row.bot.paused)}
      onPress={() =>
        props.onOpen(
          row,
          row.kind === 'bot' && row.bot.surface === 'tui' ? undefined : previewPaneKey
        )
      }
      titleMark={
        row.kind === 'shared' ? (
          <Users size={14} color={colors.textSecondary} accessibilityLabel={row.preview} />
        ) : null
      }
      titleTrailing={row.needsYou > 0 ? <MobileBotNeedsYouCount count={row.needsYou} /> : null}
    />
  )
})

/** Home's bot rows, kept from redrawing while their list is unchanged; a group draws no hairlines. */
export const MobileHomeBotRows = memo(function MobileHomeBotRows(props: {
  rows: readonly HomeBotRow[]
  grouped?: boolean
  /** Keys of the rows whose line names their computer. */
  nameComputer?: ReadonlySet<string>
  onOpen: (row: HomeBotRow, paneKey?: string) => void
}) {
  return props.rows.map((row) => (
    <MobileHomeBotRow
      key={row.key}
      row={row}
      grouped={props.grouped}
      nameComputer={props.nameComputer?.has(row.key)}
      onOpen={props.onOpen}
    />
  ))
})

/** Keys of the rows another row shares a name with on another computer: their lines name their own. */
export function homeBotRowsNamingComputer(rows: readonly HomeBotRow[]): ReadonlySet<string> {
  const placesByTitle = new Map<string, Set<string>>()
  for (const row of rows) {
    const places = placesByTitle.get(row.title) ?? new Set<string>()
    places.add(row.placeKey)
    placesByTitle.set(row.title, places)
  }
  return new Set(
    rows.filter((row) => (placesByTitle.get(row.title)?.size ?? 0) > 1).map((row) => row.key)
  )
}
