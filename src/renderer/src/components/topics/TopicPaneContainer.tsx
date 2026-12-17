import { useCallback, useEffect, useState } from 'react'
import { Loader2, RefreshCw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  TOPIC_OWNER_PARTICIPANT_ID,
  TOPIC_READ_MAX_LIMIT,
  type TopicEventRecord,
  type TopicMemberRecord,
  type TopicPostResult,
  type TopicRecord
} from '../../../../shared/topics/topic-schema'
import { archiveTopic, getTopic, postTopicEvent, readTopicEvents } from '@/lib/topic-rpc'
import { TopicView } from './TopicView'
import type { TopicComposerSubmitPayload } from './TopicComposer'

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
    }

/** The window speaks as the person, whom the host names from the caller; the post carries no author. */
async function submitTopicEvent(input: {
  topicId: string
  payload: TopicComposerSubmitPayload
}): Promise<TopicPostResult | null> {
  try {
    return await postTopicEvent({
      topicId: input.topicId,
      kind: input.payload.kind,
      digest: input.payload.digest,
      body: input.payload.body,
      mentions: input.payload.mentions
    })
  } catch {
    return null
  }
}

/** The whole log, a page at a time; reading it as the person clears their unread count. */
async function readWholeTopic(topicId: string): Promise<TopicEventRecord[]> {
  const events: TopicEventRecord[] = []
  for (;;) {
    const page = await readTopicEvents({
      topicId,
      participantId: TOPIC_OWNER_PARTICIPANT_ID,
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

  const load = useCallback(async () => {
    setState({ status: 'loading' })
    try {
      const [detail, events] = await Promise.all([getTopic({ topicId }), readWholeTopic(topicId)])
      if (!detail) {
        setState({ status: 'not-found' })
        return
      }
      setState({ status: 'ready', topic: detail.topic, members: detail.members, events })
    } catch (error) {
      setState({
        status: 'error',
        message: error instanceof Error ? error.message : 'Failed to load topic'
      })
    }
  }, [topicId])

  useEffect(() => {
    void load()
  }, [load])

  const handlePostEvent = useCallback(
    async (payload: TopicComposerSubmitPayload) => {
      setSubmitting(true)
      const result = await submitTopicEvent({ topicId, payload })
      setSubmitting(false)
      if (result) {
        setState((prev) =>
          prev.status === 'ready'
            ? {
                ...prev,
                // The person speaking refills the budget the host keeps.
                topic: { ...prev.topic, wakesPaused: result.paused },
                events: [...prev.events, result.event]
              }
            : prev
        )
      }
    },
    [topicId]
  )

  const handleArchiveTopic = useCallback(async (id: string) => {
    const result = await archiveTopic({ topicId: id, summary: 'Topic archived by owner.' })
    setState((prev) =>
      prev.status === 'ready'
        ? { ...prev, topic: result.topic, events: [...prev.events, result.event] }
        : prev
    )
  }, [])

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
      topic={state.topic}
      members={state.members}
      events={state.events}
      submitting={submitting}
      onPostEvent={handlePostEvent}
      onArchiveTopic={handleArchiveTopic}
    />
  )
}
