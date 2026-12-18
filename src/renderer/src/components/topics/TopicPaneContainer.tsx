import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Loader2, RefreshCw } from 'lucide-react'
import { toast } from 'sonner'
import { Button } from '@/components/ui/button'
import {
  TOPIC_READ_MAX_LIMIT,
  type TopicDigest,
  type TopicEventRecord,
  type TopicMemberRecord,
  type TopicRecord
} from '../../../../shared/topics/topic-schema'
import {
  archiveTopic,
  getTopic,
  getTopicDigest,
  postTopicEvent,
  readTopicEvents
} from '@/lib/topic-rpc'
import { useBots } from '@/lib/bot-catalog'
import type { Bot } from '../../../../shared/bot-types'
import { TopicView } from './TopicView'
import type { TopicComposerSubmitPayload } from './TopicComposer'
import { openTopicMemberSession, resolveTopicParticipantName } from './topic-participant-utils'

type TopicPaneContainerProps = {
  topicId: string
}

type TopicPaneState =
  | { status: 'loading' }
  | { status: 'error'; message: string }
  | { status: 'not-found' }
  | {
      status: 'ready'
      topic: TopicRecord
      members: TopicMemberRecord[]
      events: TopicEventRecord[]
      digest: TopicDigest | null
    }

type PostOutcome =
  | {
      ok: true
      result: Awaited<ReturnType<typeof postTopicEvent>>
      digest: TopicDigest | null
    }
  | { ok: false; message: string }

type ArchiveOutcome =
  | {
      ok: true
      result: Awaited<ReturnType<typeof archiveTopic>>
      digest: TopicDigest | null
    }
  | { ok: false; message: string }

async function submitTopicPost(
  topicId: string,
  payload: TopicComposerSubmitPayload
): Promise<PostOutcome> {
  try {
    const result = await postTopicEvent({
      topicId,
      kind: payload.kind,
      digest: payload.digest,
      body: payload.body,
      mentions: payload.mentions,
      ...(payload.resolvesSeq !== undefined ? { resolvesSeq: payload.resolvesSeq } : {})
    })
    const digest = await getTopicDigest({ topicId }).catch(() => null)
    return { ok: true, result, digest }
  } catch (error) {
    return {
      ok: false,
      message: error instanceof Error ? error.message : 'Failed to post to topic'
    }
  }
}

async function submitTopicArchive(topicId: string): Promise<ArchiveOutcome> {
  try {
    const result = await archiveTopic({ topicId, summary: 'Topic archived by owner.' })
    const digest = await getTopicDigest({ topicId }).catch(() => null)
    return { ok: true, result, digest }
  } catch (error) {
    return {
      ok: false,
      message: error instanceof Error ? error.message : 'Failed to archive topic'
    }
  }
}

/** The whole log, a page at a time; reading it as the person clears their unread count. */
async function readWholeTopic(topicId: string): Promise<TopicEventRecord[]> {
  const events: TopicEventRecord[] = []
  for (;;) {
    const page = await readTopicEvents({
      topicId,
      sinceSeq: events.at(-1)?.seq ?? 0,
      limit: TOPIC_READ_MAX_LIMIT
    })
    events.push(...page)
    if (page.length < TOPIC_READ_MAX_LIMIT) {
      return events
    }
  }
}

export function TopicPaneContainer({ topicId }: TopicPaneContainerProps): React.JSX.Element {
  const [state, setState] = useState<TopicPaneState>({ status: 'loading' })
  const [submitting, setSubmitting] = useState(false)
  const [archiving, setArchiving] = useState(false)
  const loadSeqRef = useRef(0)
  const bots = useBots()

  const botsById = useMemo(() => {
    const map = new Map<string, Bot>()
    for (const bot of bots) {
      if (!map.has(bot.id)) {
        map.set(bot.id, bot)
      }
    }
    return map
  }, [bots])

  const load = useCallback(async () => {
    const reqSeq = ++loadSeqRef.current
    setState({ status: 'loading' })
    try {
      const [detail, events, digest] = await Promise.all([
        getTopic({ topicId }),
        readWholeTopic(topicId),
        getTopicDigest({ topicId }).catch(() => null)
      ])
      if (reqSeq !== loadSeqRef.current) {
        return
      }
      if (!detail) {
        setState({ status: 'not-found' })
        return
      }
      setState({ status: 'ready', topic: detail.topic, members: detail.members, events, digest })
    } catch (error) {
      if (reqSeq !== loadSeqRef.current) {
        return
      }
      setState({
        status: 'error',
        message: error instanceof Error ? error.message : 'Failed to load topic'
      })
    }
  }, [topicId])

  useEffect(() => {
    void load()
    return () => {
      // Cancel in-flight fetches if the pane unmounts or switches to another topicId.
      loadSeqRef.current += 1
    }
  }, [load])

  const handlePostEvent = useCallback(
    async (payload: TopicComposerSubmitPayload): Promise<boolean> => {
      setSubmitting(true)
      const outcome = await submitTopicPost(topicId, payload)
      setSubmitting(false)
      if (!outcome.ok) {
        toast.error(outcome.message)
        return false
      }
      // Owner post refills the budget to 0 before delivering this post's own wakes.
      const wokenCount = outcome.result.wakes.filter((wake) => wake.woken).length
      setState((prev) =>
        prev.status === 'ready' && prev.topic.id === topicId
          ? {
              ...prev,
              topic: { ...prev.topic, wakesPaused: outcome.result.paused, wakesSpent: wokenCount },
              events: [...prev.events, outcome.result.event],
              digest: outcome.digest ?? prev.digest
            }
          : prev
      )
      return true
    },
    [topicId]
  )

  const handleArchiveTopic = useCallback(async (id: string) => {
    setArchiving(true)
    const outcome = await submitTopicArchive(id)
    setArchiving(false)
    if (!outcome.ok) {
      toast.error(outcome.message)
      return
    }
    setState((prev) =>
      prev.status === 'ready' && prev.topic.id === id
        ? {
            ...prev,
            topic: outcome.result.topic,
            events: [...prev.events, outcome.result.event],
            digest: outcome.digest ?? prev.digest
          }
        : prev
    )
  }, [])

  const handleOpenMember = useCallback(
    (member: TopicMemberRecord) => {
      const memberById = new Map(
        state.status === 'ready' ? state.members.map((m) => [m.participantId, m] as const) : []
      )
      const displayName = resolveTopicParticipantName(
        member.participantId,
        member.participantKind,
        memberById,
        botsById
      )
      void openTopicMemberSession(member, displayName, botsById).catch((error: unknown) => {
        toast.error(error instanceof Error ? error.message : `Could not open ${displayName}`)
      })
    },
    [botsById, state]
  )

  if (state.status === 'loading') {
    return (
      <div className="flex h-full items-center justify-center gap-2 text-xs text-muted-foreground">
        <Loader2 className="size-4 animate-spin" />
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

  return (
    <TopicView
      key={state.topic.id}
      topic={state.topic}
      members={state.members}
      events={state.events}
      digest={state.digest}
      bots={bots}
      submitting={submitting}
      archiving={archiving}
      onPostEvent={handlePostEvent}
      onArchiveTopic={handleArchiveTopic}
      onOpenMember={handleOpenMember}
    />
  )
}
