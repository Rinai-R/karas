import { createContext, useContext, useEffect, useMemo, useState } from 'react'
import { AppState, Text, View } from 'react-native'
import { ChevronRight } from 'lucide-react-native'
import { BOT_WORK_KINDS, botChangeConcerns } from '../../../src/shared/bots/bot-change-scope'
import type { BotChatTreeWorker } from '../../../src/shared/bots/bot-chat-tree'
import type { BotGroupRoomRow } from '../../../src/shared/bots/bot-group-room-order'
import type { BotGroupTurn } from '../../../src/shared/bots/bot-group-schema'
import { LOCAL_EXECUTION_HOST_ID } from '../../../src/shared/execution-host/execution-host'
import { MotionPressable } from '../components/MotionPressable'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { radii, spacing, type } from '../theme/mobile-theme'
import { themedStyleSheet, useThemedStyles } from '../theme/themed-styles'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import {
  hostBotTreeKey,
  startBotChatTreeReads,
  type HostBotChatTrees,
  type WantedBotChatTree
} from './bot-chat-tree-reads'
import type { BotGroupRoomPlace } from './bot-group-room-host'
import { startHostBotRefresh } from './host-bot-refresh'
import {
  useOpenWorkspaceWorker,
  workerCanOpen,
  WorkerSignal,
  workerStatus,
  workerStatusLabel
} from './MobileBotWorkspaceWorker'

/** The transcript supplies the exact dispatches a turn started. Only their owners need a tree. */
export function useMobileBotGroupWorkers(
  client: RpcClient,
  place: BotGroupRoomPlace,
  timeline: readonly BotGroupRoomRow[],
  visible: boolean,
  onError: (message: string) => void
) {
  const t = useMobileTranslation()
  const hostId = place.executionHost ?? LOCAL_EXECUTION_HOST_ID
  const open = useOpenWorkspaceWorker({ client, ...place, visible, onError })
  const [trees, setTrees] = useState<HostBotChatTrees>(() => new Map())
  const [reads] = useState(() => startBotChatTreeReads(setTrees))
  const dispatches = useMemo(() => {
    const owners = new Map<string, string>()
    for (const post of timeline) {
      for (const turn of post.turns) {
        for (const dispatchId of turn.workerDispatchIds ?? []) {
          owners.set(dispatchId, turn.botId)
        }
      }
    }
    return owners
  }, [timeline])
  const hasWorkers = dispatches.size > 0
  useEffect(() => {
    if (!visible || !hasWorkers) {
      return
    }
    const unsubscribe = startHostBotRefresh({
      client,
      appState: AppState,
      listed: () => true,
      eventsFromThisHost: hostId === LOCAL_EXECUTION_HOST_ID,
      refresh: (scope) =>
        reads.readWhere(({ botId }) => botChangeConcerns(scope, { botId, kinds: BOT_WORK_KINDS }))
    })
    return () => {
      unsubscribe()
      reads.stop()
    }
  }, [client, hasWorkers, hostId, reads, visible])
  useEffect(() => {
    if (!visible) {
      return
    }
    const wanted = new Map<string, WantedBotChatTree>()
    for (const botId of new Set(dispatches.values())) {
      wanted.set(hostBotTreeKey(hostId, botId), { hostId, botId, client })
    }
    reads.want(wanted)
  }, [client, dispatches, hostId, reads, visible])
  const byDispatch = useMemo(() => {
    const linked = new Map<string, BotChatTreeWorker>()
    const index = (worker: BotChatTreeWorker) => {
      if (worker.dispatchId && dispatches.has(worker.dispatchId)) {
        linked.set(worker.dispatchId, worker)
      }
    }
    for (const tree of trees.values()) {
      if (tree !== 'loading') {
        for (const chat of tree.chats) {
          chat.running.forEach(index)
          chat.finished.forEach(index)
        }
      }
    }
    // A finished worker outside the tree's first page still opens by the turn's dispatch id.
    for (const dispatchId of dispatches.keys()) {
      if (!linked.has(dispatchId)) {
        linked.set(dispatchId, {
          key: `worker:${dispatchId}`,
          dispatchId,
          state: 'unreachable',
          startedAt: 0,
          title: t('bots.workspace.openWorker', 'Open worker')
        })
      }
    }
    return linked
  }, [dispatches, t, trees])
  return useMemo(() => ({ byDispatch, open, visible }), [byDispatch, open, visible])
}

type GroupWorkers = {
  byDispatch: ReadonlyMap<string, BotChatTreeWorker>
  open: (worker: BotChatTreeWorker) => void
  visible: boolean
}

export const GroupWorkersContext = createContext<GroupWorkers | null>(null)

export function MobileBotGroupWorkerLinks({ turn }: { turn: BotGroupTurn }) {
  const context = useContext(GroupWorkersContext)
  const styles = useThemedStyles(stylesSheet)
  const colors = useMobileColors()
  const t = useMobileTranslation()
  if (!context) {
    return null
  }
  return turn.workerDispatchIds?.map((id) => {
    const worker = context.byDispatch.get(id)
    if (!worker) {
      return null
    }
    const status = workerStatus(worker)
    const title = worker.title || t('bots.chats.untitledWorker', 'Worker')
    const detail = `${worker.agent || turn.botName} · ${workerStatusLabel(status, t)}`
    const enabled = context.visible && workerCanOpen(worker)
    return (
      <MotionPressable
        key={id}
        accessibilityRole="button"
        accessibilityLabel={`${title}, ${detail}`}
        disabled={!enabled}
        onPress={() => context.open(worker)}
        style={styles.link}
      >
        <WorkerSignal status={status} />
        <View style={styles.body}>
          <Text numberOfLines={2} style={styles.title}>
            {title}
          </Text>
          <Text numberOfLines={1} style={[styles.detail, status === 'needs-you' && styles.pending]}>
            {detail}
          </Text>
        </View>
        {enabled ? <ChevronRight size={16} color={colors.textSecondary} /> : null}
      </MotionPressable>
    )
  })
}

const stylesSheet = themedStyleSheet((colors) => ({
  link: {
    flexDirection: 'row',
    alignItems: 'center',
    borderRadius: radii.surface,
    padding: spacing.md,
    marginHorizontal: spacing.lg,
    marginBottom: spacing.sm,
    gap: spacing.md,
    backgroundColor: colors.glassVeil,
    borderTopColor: colors.cardTopRim,
    borderTopWidth: 1
  },
  body: { flex: 1, gap: spacing.xxs },
  title: { ...type.chatAuthor, color: colors.textPrimary },
  detail: { ...type.meta, color: colors.textSecondary },
  pending: { color: colors.statusAmberText }
}))
