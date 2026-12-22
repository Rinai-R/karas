import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react'
import { RefreshCw } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import { LoadingSpinner } from '@/components/ui/LoadingSpinner'
import { useTranslate } from '@/i18n/use-translate'
import { translate } from '@/i18n/i18n'
import { openBotItem } from '@/components/bots/items/bot-item-open'
import { useHostBots } from '@/lib/bot-catalog'
import { onBotsChanged } from '@/lib/bots-changed-window-event'
import { LOCAL_EXECUTION_HOST_ID } from '../../../../shared/execution-host/execution-host'
import { botItemsNoticeParts } from '../../../../shared/bots/bot-items-notice-parts'
import type { TopicMemberRecord } from '../../../../shared/topics/topic-schema'
import { TopicView } from './TopicView'
import { openTopicMemberSession } from './topic-participant-utils'
import {
  changeTopic,
  readTopicPane,
  type TopicPaneAction,
  type TopicPaneChange,
  type TopicPaneData
} from './topic-pane-data'

type TopicPaneContainerProps = { topicId: string }

type TopicPaneState =
  | { status: 'loading' }
  | { status: 'error'; message: string }
  | { status: 'not-found' }
  | { status: 'ready'; data: TopicPaneData; refreshError?: string }

export function TopicPaneContainer({ topicId }: TopicPaneContainerProps): React.JSX.Element {
  return <TopicPane key={topicId} topicId={topicId} />
}

function TopicPane({ topicId }: TopicPaneContainerProps): React.JSX.Element {
  const t = useTranslate()
  const [state, setState] = useState<TopicPaneState>({ status: 'loading' })
  const [pending, setPending] = useState<TopicPaneAction | null>(null)
  const request = useRef(0)
  const writing = useRef(false)
  const itemRefreshDue = useRef(false)
  const bots = useHostBots(LOCAL_EXECUTION_HOST_ID)
  const botsById = useMemo(() => new Map(bots.map((bot) => [bot.id, bot])), [bots])

  const load = useCallback(
    async (
      previous?: Extract<TopicPaneState, { status: 'ready' }>,
      action?: TopicPaneAction
    ): Promise<boolean> => {
      if (writing.current) {
        return false
      }
      const version = ++request.current
      let change: TopicPaneChange | undefined
      if (previous && action) {
        writing.current = true
        setPending(action)
        try {
          change = await changeTopic(previous.data, action)
        } catch (error) {
          if (version === request.current) {
            writing.current = false
            setPending(null)
            toast.error(
              error instanceof Error
                ? error.message
                : translate('topics.updateFailed', 'Failed to update topic')
            )
          }
          return false
        }
        if (version !== request.current) {
          return false
        }
        if (change.warning) {
          toast.warning(change.warning)
        }
      } else if (!previous) {
        setPending(null)
        setState({ status: 'loading' })
      }
      itemRefreshDue.current = false
      try {
        // A failed refresh may have missed replies before the committed event. Rebuild the log once.
        const data = await readTopicPane(
          topicId,
          previous?.refreshError ? [] : previous?.data.events,
          change?.linked
        )
        if (version === request.current) {
          setState(data ? { status: 'ready', data } : { status: 'not-found' })
        }
      } catch (error) {
        if (version === request.current) {
          const message = error instanceof Error ? error.message : 'Failed to load topic'
          setState(
            previous
              ? {
                  status: 'ready',
                  data: change?.committed() ?? previous.data,
                  refreshError: message
                }
              : { status: 'error', message }
          )
        }
      }
      if (version !== request.current) {
        return false
      }
      if (change) {
        writing.current = false
        setPending(null)
      }
      return true
    },
    [topicId]
  )

  useEffect(() => {
    void load()
    return () => {
      request.current += 1
      writing.current = false
    }
  }, [load])

  const botId = state.status === 'ready' ? state.data.topic.ownerBotId : undefined
  const itemUid = state.status === 'ready' ? state.data.topic.itemUid : undefined
  const refreshItem = useEffectEvent(() => {
    if (writing.current) {
      itemRefreshDue.current = true
    } else if (state.status === 'ready') {
      void load(state)
    }
  })
  useEffect(() => {
    if (!botId || !itemUid) {
      return
    }
    return onBotsChanged(
      (_host, scope) => {
        const changed = botItemsNoticeParts(scope, botId)
        if (!changed || changed.includes(itemUid)) {
          refreshItem()
        }
      },
      LOCAL_EXECUTION_HOST_ID,
      { botId, kinds: ['items'] }
    )
  }, [botId, itemUid])

  useEffect(() => {
    if (!pending && itemRefreshDue.current) {
      refreshItem()
    }
  }, [pending, state])

  const handleOpenMember = useCallback(
    (member: TopicMemberRecord, displayName: string) => {
      void openTopicMemberSession(member, displayName, botsById).catch((error: unknown) => {
        toast.error(error instanceof Error ? error.message : `Could not open ${displayName}`)
      })
    },
    [botsById]
  )

  if (state.status === 'loading') {
    return (
      <div className="flex h-full items-center justify-center gap-2 text-xs text-muted-foreground">
        <LoadingSpinner className="size-4" />
        <span>Loading topic...</span>
      </div>
    )
  }

  if (state.status === 'not-found') {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-xs text-muted-foreground">
        <span>Topic not found.</span>
      </div>
    )
  }

  if (state.status === 'error') {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 p-4 text-center">
        <p className="text-xs text-destructive">{state.message}</p>
        <Button variant="outline" size="sm" onClick={() => void load()}>
          <RefreshCw className="mr-1.5 size-3.5" />
          Retry
        </Button>
      </div>
    )
  }

  const { data, refreshError } = state
  const apply = (action: TopicPaneAction): Promise<boolean> => load(state, action)

  return (
    <div className="flex h-full min-h-0 flex-col">
      {refreshError ? (
        <div
          role="alert"
          className="flex items-center gap-2 border-b border-border px-5 py-2 text-xs text-destructive"
        >
          <span className="min-w-0 flex-1 break-words">{refreshError}</span>
          <Button variant="outline" size="xs" disabled={!!pending} onClick={() => void load(state)}>
            {t('topics.retryRefresh', 'Retry refresh')}
          </Button>
        </div>
      ) : null}
      <TopicView
        {...data}
        bots={bots}
        submitting={pending?.kind === 'post'}
        archiving={pending?.kind === 'archive'}
        pendingAction={pending?.kind === 'post' || pending?.kind === 'archive' ? null : pending}
        onPostEvent={(payload) => apply({ kind: 'post', payload })}
        onArchiveTopic={() => void apply({ kind: 'archive' })}
        onOverviewAction={(action) => void apply(action)}
        onOpenItem={(uid) =>
          openBotItem({ hostId: LOCAL_EXECUTION_HOST_ID, id: data.topic.ownerBotId }, uid)
        }
        onOpenMember={handleOpenMember}
      />
    </div>
  )
}
