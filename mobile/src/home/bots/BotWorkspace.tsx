import { useFocusEffect } from 'expo-router'
import { BotPicker } from './BotPicker'
import { filteredWorkers } from './workspace-worker-filter'
import {
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ListFilter,
  MessageSquare,
  Search,
  X
} from 'lucide-react-native'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { AppState, FlatList, Text, TextInput, View } from 'react-native'
import { BOT_WORK_KINDS } from '../../../../src/shared/bots/bot-change-scope'
import { CHAT_TREE_CAPS } from '../../../../src/shared/bots/bot-chat-tree'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../src/shared/execution-host/execution-host'
import { mobileBotAvatarSource } from '../../bots/host-bot-row-facts'
import { startHostBotRefresh } from '../../bots/host-bot-refresh'
import { useNeedsYouAnswer } from '../../bots/items/MobileBotNeedsYouAnswers'
import {
  CoordinatorApprovalStream,
  WorkerApprovalAnswers
} from '../../bots/items/MobileBotWorkerApprovalAnswers'
import { useNeedsYouAnswersOwner } from '../../bots/items/needs-you-held-answers'
import { MobileBotAvatar } from '../../bots/MobileBotAvatar'
import { BotWorkspaceHeader, filters, type Filter } from './BotWorkspaceHeader'
import {
  useOpenWorkspaceWorker,
  workerCanOpen,
  WorkerSignal,
  workerStatusLabel
} from '../../bots/MobileBotWorkspaceWorker'
import { botPlaceClient } from '../../bots/use-open-bot-home'
import { usePhoneBotChatTree } from '../../bots/use-phone-bot-chat-tree'
import { MotionPressable } from '../../components/MotionPressable'
import { DisclosureChevron } from '../../components/list/DisclosureChevron'
import { AutoHeight } from '../../components/motion/AutoHeight'
import { triggerSelection } from '../../platform/haptics/haptics'
import { TransientToast, useTransientToast } from '../../components/feedback/TransientToast'
import { HostStatusGatesContext } from '../../components/host-connection/host-protocol-gates-context'
import { ActionSheetModal, type ActionSheetAction } from '../../components/sheets/ActionSheetModal'
import { formatEventTime } from '../../i18n/event-time-format'
import { intlLocaleFor } from '../../i18n/ui-intl-locale'
import { useMobileTranslation, useMobileUiLocale } from '../../i18n/use-mobile-translation'
import { workspaceStylesSheet as stylesSheet } from './bot-workspace-styles'
import { useThemedStyles } from '../../theme/themed-styles'
import { useMobileColors } from '../../theme/use-mobile-color-scheme'
import { useHostStatusGates } from '../../transport/connection/host-status-gates'
import type { MobileHomeData } from '../use-mobile-home-data'
import type { HomeBotRow } from './home-bot-rows'
import { workspaceTopics, workspaceWorkers, type WorkspaceBot } from './bot-workspace-rows'

type WorkspaceProps = {
  data: MobileHomeData
  row: WorkspaceBot
  onBack: () => void
  onOpenBot: (row: HomeBotRow, paneKey?: string) => void
}

export function BotWorkspace(props: WorkspaceProps) {
  // Switching computers must drop paged workers and held filters, even for equal bot ids.
  return <WorkspaceContents key={`${props.row.computerKey}\n${props.row.key}`} {...props} />
}

function WorkspaceContents({ data, row, onBack, onOpenBot }: WorkspaceProps) {
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const t = useMobileTranslation()
  const locale = intlLocaleFor(useMobileUiLocale())
  const [focused, setFocused] = useState(false)
  useFocusEffect(
    useCallback(() => {
      setFocused(true)
      return () => setFocused(false)
    }, [])
  )
  const [sheet, setSheet] = useState<'switch' | 'filter' | null>(null)
  const [search, setSearch] = useState<string | null>(null)
  const [status, setStatus] = useState<Filter | null>(null)
  const [topicKey, setTopicKey] = useState<string | null>(null)
  const [expanded, setExpanded] = useState(false)
  const { message, action, showToast } = useTransientToast()
  useNeedsYouAnswersOwner(focused, showToast)
  const answer = useNeedsYouAnswer(showToast)
  const { pairedHostId, executionHost, bot } = row
  const paired = data.allClients.find((entry) => entry.hostId === pairedHostId)?.client
  const client = useMemo(
    () => (paired ? botPlaceClient(paired, { pairedHostId, executionHost }) : null),
    [paired, pairedHostId, executionHost]
  )
  const connected = !row.offline && client !== null && data.hostStates[pairedHostId] === 'connected'
  const showing = focused && connected
  const local = executionHost === LOCAL_EXECUTION_HOST_ID
  const gates = useHostStatusGates({
    client: showing ? client : null,
    connState: showing ? 'connected' : 'disconnected',
    hostId: local ? pairedHostId : undefined
  })
  const [reads, setReads] = useState(0)
  const tree = usePhoneBotChatTree({ client, botId: bot.id, showing, reads })
  useEffect(() => {
    if (!showing || !client) {
      return
    }
    // The tree already reads on mount and on focus. Subscribe only for subsequent changes.
    let initial = true
    const stop = startHostBotRefresh({
      client,
      appState: AppState,
      interest: () => ({ botId: bot.id, kinds: BOT_WORK_KINDS }),
      eventsFromThisHost: local,
      listed: () => true,
      refresh: () => {
        if (!initial) {
          setReads((value) => value + 1)
        }
      }
    })
    initial = false
    return stop
  }, [showing, client, local, bot.id])
  const openWorker = useOpenWorkspaceWorker({
    client,
    pairedHostId,
    executionHost,
    visible: showing,
    standalone: true,
    onError: showToast
  })
  const topics = useMemo(() => workspaceTopics(data.bots.rows, row), [data.bots.rows, row])
  const chats = tree.kind === 'tree' && connected ? tree.chats : null
  const info = data.worktreeInfo[pairedHostId]
  const { rows, pages } = useMemo(
    () => workspaceWorkers(row, topics, chats ?? [], info, data.bots.labels, t),
    [row, topics, chats, info, data.bots.labels, t]
  )
  const currentTopic = topics.find((entry) => entry.key === topicKey)
  const query = search?.trim().toLocaleLowerCase(locale) ?? ''
  const matchingTopics = query
    ? topics.filter((entry) =>
        `${entry.title} ${entry.preview}`.toLocaleLowerCase(locale).includes(query)
      )
    : topics
  const selected = rows.filter(
    (entry) =>
      (!currentTopic || entry.topic === currentTopic) &&
      (!query || `${entry.title} ${entry.detail}`.toLocaleLowerCase(locale).includes(query))
  )
  const more = currentTopic ? pages.filter((page) => page.topic === currentTopic) : pages
  const remaining = more.reduce((total, page) => total + page.remaining, 0)
  const nextPage = more[0]
  const { counts, coordinators, showHistory, items, visibleCount, failed } = filteredWorkers(
    selected,
    status,
    query,
    remaining,
    expanded
  )
  const hasFailures =
    failed || (!query && !currentTopic && chats?.some((chat) => chat.failedTotal > 0))
  const labels = {
    'needs-you': workerStatusLabel('needs-you', t),
    running: workerStatusLabel('running', t),
    finished: hasFailures ? t('bots.workspace.history', 'Finished') : workerStatusLabel('done', t)
  }
  const totals = filters.filter((key) => counts[key] > 0)

  const clear = () => {
    setTopicKey(null)
    setStatus(null)
  }
  const toggleHistory = () => {
    triggerSelection()
    setExpanded((value) => !value)
  }
  const filterLabel = [currentTopic?.title, status && labels[status]].filter(Boolean).join(' · ')
  const switchLabel = t('bots.workspace.switch', 'Switch bot')
  const filterTitle = t('bots.workspace.filter', 'Filter workers')
  const searchTitle = t('bots.workspace.search', 'Search topics and workers')
  const actions: ActionSheetAction[] = []
  if (sheet === 'filter') {
    actions.push({
      label: t('bots.workspace.all', 'All workers'),
      icon: ListFilter,
      checked: !status && !currentTopic,
      onPress: clear
    })
    for (const key of filters) {
      actions.push({
        id: key,
        label: labels[key],
        group: 'state',
        checked: key === status,
        renderIcon: () => <WorkerSignal status={key === 'finished' ? 'done' : key} />,
        onPress: () => setStatus(status === key ? null : key)
      })
    }
    for (const entry of topics) {
      actions.push({
        id: entry.key,
        label: entry.title,
        group: 'topic',
        icon: MessageSquare,
        checked: currentTopic === entry,
        onPress: () => setTopicKey(currentTopic === entry ? null : entry.key)
      })
    }
  }
  const stale = !showing || tree.refreshFailed
  return (
    <HostStatusGatesContext.Provider value={gates}>
      <View style={styles.screen}>
        <View style={styles.nav}>
          <MotionPressable
            style={[styles.glass, styles.round]}
            accessibilityRole="button"
            accessibilityLabel={t('common.back', 'Back')}
            onPress={search === null ? onBack : () => setSearch(null)}
          >
            <ChevronLeft size={21} color={colors.textPrimary} />
          </MotionPressable>
          {search === null ? (
            <MotionPressable
              style={[styles.glass, styles.picker]}
              accessibilityRole="button"
              accessibilityLabel={`${switchLabel}, ${row.title}`}
              onPress={() => setSheet('switch')}
            >
              <MobileBotAvatar
                avatar={mobileBotAvatarSource(bot, row.computerKey)}
                size={28}
                circular
              />
              <Text numberOfLines={1} style={styles.pickerName}>
                {row.title}
              </Text>
              <ChevronDown size={15} color={colors.textSecondary} />
            </MotionPressable>
          ) : (
            <TextInput
              style={[styles.glass, styles.search]}
              autoFocus
              autoCapitalize="none"
              autoCorrect={false}
              returnKeyType="search"
              value={search}
              accessibilityLabel={searchTitle}
              placeholder={searchTitle}
              placeholderTextColor={colors.textSecondary}
              onChangeText={setSearch}
            />
          )}
          <MotionPressable
            style={[styles.glass, styles.round]}
            accessibilityRole="button"
            accessibilityLabel={search === null ? searchTitle : t('common.close', 'Close')}
            onPress={() => setSearch(search === null ? '' : null)}
          >
            {search === null ? (
              <Search size={20} color={colors.textPrimary} />
            ) : (
              <X size={20} color={colors.textPrimary} />
            )}
          </MotionPressable>
        </View>
        {!stale
          ? [...coordinators].map((id) => (
              <CoordinatorApprovalStream key={id} sessionId={id} client={client} disabled={false} />
            ))
          : null}
        <FlatList
          key={`${search === null ? 'workspace' : 'search'}:${status ?? ''}:${currentTopic?.key ?? ''}`}
          contentContainerStyle={styles.content}
          keyboardDismissMode="on-drag"
          keyboardShouldPersistTaps="handled"
          data={items}
          keyExtractor={(item) => (item === 'archive' ? item : item.worker.key)}
          ListHeaderComponent={
            <BotWorkspaceHeader
              searching={search !== null}
              totals={totals}
              status={status}
              setStatus={setStatus}
              counts={counts}
              labels={labels}
              matchingTopics={matchingTopics}
              onOpenBot={onOpenBot}
              query={query}
              visibleCount={visibleCount}
              filterTitle={filterTitle}
              onFilter={() => setSheet('filter')}
              filterLabel={filterLabel}
              clear={clear}
              connected={connected}
              hostLabel={row.hostLabel}
              tree={tree}
              empty={!items.length}
            />
          }
          renderItem={({ item }) => {
            if (item === 'archive') {
              return (
                <MotionPressable
                  accessibilityRole="button"
                  accessibilityState={{ expanded }}
                  style={styles.line}
                  onPress={toggleHistory}
                >
                  <DisclosureChevron expanded={expanded} collapsedDeg={0} expandedDeg={90}>
                    <ChevronRight size={15} color={colors.textSecondary} />
                  </DisclosureChevron>
                  <Text style={styles.secondary}>
                    {labels.finished} {counts.finished}
                  </Text>
                </MotionPressable>
              )
            }
            const { worker, title, detail, at, status: state, coordinator } = item
            const word = workerStatusLabel(state, t)
            const time = at > 0 ? formatEventTime(at, locale) : ''
            const askKey = `worker:${worker.key}@${worker.startedAt || ''}`
            const disabled = !connected || !workerCanOpen(worker)
            const signalStyle = state === 'needs-you' ? styles.amber : styles.failed
            return (
              <View>
                <MotionPressable
                  style={styles.worker}
                  disabled={disabled}
                  accessibilityRole="button"
                  accessibilityLabel={[title, word, detail, time].filter(Boolean).join(', ')}
                  onPress={() => openWorker(worker)}
                >
                  <View style={styles.signal}>
                    <WorkerSignal status={state} />
                  </View>
                  <View style={[styles.details, styles.divider]}>
                    <View style={styles.row}>
                      <Text numberOfLines={1} style={styles.primary}>
                        {title}
                      </Text>
                      {state === 'needs-you' || state === 'failed' ? (
                        <Text style={[styles.meta, signalStyle]}>{word}</Text>
                      ) : null}
                      {time ? <Text style={styles.time}>{time}</Text> : null}
                    </View>
                    <Text numberOfLines={1} style={styles.meta}>
                      {['idle', 'asking-bot', 'unreachable'].includes(state)
                        ? `${word} · ${detail}`
                        : detail}
                    </Text>
                  </View>
                </MotionPressable>
                {state === 'needs-you' && worker.dispatchId && !stale ? (
                  <AutoHeight>
                    <WorkerApprovalAnswers
                      worker={worker}
                      coordinatorSessionId={coordinator}
                      askKey={askKey}
                      title={title}
                      disabled={stale}
                      answer={answer(askKey)}
                    />
                  </AutoHeight>
                ) : null}
              </View>
            )
          }}
          ListFooterComponent={
            showHistory && nextPage && tree.kind === 'tree' && connected ? (
              <MotionPressable
                style={styles.line}
                accessibilityRole="button"
                onPress={() => tree.loadMore(nextPage.chatId)}
              >
                <Text style={styles.secondary}>
                  {t('bots.chats.earlier', 'Show {{count}} earlier', {
                    count: Math.min(nextPage.remaining, CHAT_TREE_CAPS.step)
                  })}
                </Text>
              </MotionPressable>
            ) : undefined
          }
        />
        <BotPicker
          bot={row}
          rows={data.bots.rows}
          onSelect={onOpenBot}
          visible={sheet === 'switch'}
          onClose={() => setSheet(null)}
        />
        <ActionSheetModal
          visible={sheet === 'filter'}
          title={filterTitle}
          actions={actions}
          onClose={() => setSheet(null)}
        />
        <TransientToast message={message} action={action} bottomInset={0} />
      </View>
    </HostStatusGatesContext.Provider>
  )
}
