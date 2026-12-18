import { useCallback, useEffect, useRef } from 'react'
import { View } from 'react-native'
import {
  AudioLines,
  CircleCheck,
  CircleHelp,
  CirclePause,
  CircleX,
  MessageCircle,
  ShieldCheck
} from 'lucide-react-native'
import type { BotChatTreeWorker } from '../../../src/shared/bots/bot-chat-tree'
import {
  LOCAL_EXECUTION_HOST_ID,
  parseRoutableExecutionHostId,
  type ExecutionHostId
} from '../../../src/shared/execution-host/execution-host'
import type { Translate } from '../i18n/mobile-i18n'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { useOpenMobileSession } from '../session/use-open-mobile-session'
import { useMobileColors } from '../theme/use-mobile-color-scheme'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { openBotItemWorker } from './items/bot-item-worker-open'
import { afterNeedsYouAnswers } from './items/needs-you-held-answers'
import { botWorkerStateWord } from './MobileBotWorkerRow'

export type WorkerStatus = BotChatTreeWorker['state'] | 'idle'

export function workerStatus(worker: BotChatTreeWorker): WorkerStatus {
  return worker.state === 'running' && (worker.idle || worker.waitsOnBackground)
    ? 'idle'
    : worker.state
}

export function workerStatusLabel(status: WorkerStatus, t: Translate): string {
  switch (status) {
    case 'needs-you':
      return t('bots.workspace.pending', 'Needs you')
    case 'running':
      return t('bots.workspace.running', 'Running')
    case 'done':
      return t('bots.workspace.done', 'Completed')
    case 'idle':
      return t('bots.row.idle', 'Idle')
    case 'asking-bot':
      return t('bots.workspace.asking', 'Waiting for bot')
    case 'failed':
    case 'unreachable':
      return botWorkerStateWord(status, t) ?? ''
  }
}

const glyphs = {
  'needs-you': ShieldCheck,
  running: AudioLines,
  done: CircleCheck,
  failed: CircleX,
  idle: CirclePause,
  'asking-bot': MessageCircle,
  unreachable: CircleHelp
}

export function WorkerSignal({ status }: { status: WorkerStatus }) {
  const colors = useMobileColors()
  const Icon = glyphs[status]
  const tint =
    status === 'needs-you'
      ? colors.statusAmberText
      : status === 'running'
        ? colors.statusGreen
        : status === 'failed'
          ? colors.statusRed
          : colors.textSecondary
  return (
    <View accessibilityElementsHidden importantForAccessibility="no-hide-descendants">
      <Icon size={17} strokeWidth={status === 'running' ? 2.6 : 1.8} color={tint} />
    </View>
  )
}

export function workerCanOpen(worker: BotChatTreeWorker): boolean {
  return !worker.neverStarted && Boolean(worker.worktreeId || worker.dispatchId)
}

/** A dispatch can outlive its original pane. Resolve it on the bot's host before navigating. */
export function useOpenWorkspaceWorker({
  client,
  pairedHostId,
  executionHost = LOCAL_EXECUTION_HOST_ID,
  visible,
  standalone,
  onError
}: {
  client: RpcClient | null
  pairedHostId: string
  executionHost?: ExecutionHostId
  visible: boolean
  standalone?: boolean
  onError: (message: string) => void
}) {
  const t = useMobileTranslation()
  const openSession = useOpenMobileSession()
  const generation = useRef(0)
  useEffect(
    () => () => {
      generation.current++
    },
    [client, visible, pairedHostId, executionHost]
  )
  return useCallback(
    (worker: BotChatTreeWorker) => {
      if (!visible || !client || !workerCanOpen(worker)) {
        return
      }
      const destination = worker.hostId ? parseRoutableExecutionHostId(worker.hostId) : null
      const relayed = executionHost !== LOCAL_EXECUTION_HOST_ID
      if (
        (worker.hostId && !destination) ||
        (relayed && destination?.kind === 'runtime' && destination.id !== executionHost)
      ) {
        onError(t('bots.workspace.unreachableWorker', 'This computer can’t reach the worker.'))
        return
      }
      const target = destination?.kind === 'runtime' ? destination.id : executionHost
      const ticket = ++generation.current
      const current = () => ticket === generation.current
      afterNeedsYouAnswers(() => {
        if (!current()) {
          return
        }
        openBotItemWorker(worker, {
          client,
          loaded: [],
          current,
          showToast: onError,
          open: (found) => {
            if (!current() || !found.worktreeId) {
              return
            }
            openSession({
              hostId: pairedHostId,
              worktreeId: found.worktreeId,
              paneKey: found.paneKey,
              name: found.title,
              standalone,
              ...(target !== LOCAL_EXECUTION_HOST_ID ? { executionHost: target } : {})
            })
          }
        })
      })
    },
    [client, executionHost, onError, openSession, pairedHostId, standalone, t, visible]
  )
}
