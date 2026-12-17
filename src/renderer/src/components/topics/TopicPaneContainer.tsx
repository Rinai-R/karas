import { useCallback, useEffect, useState } from 'react'
import { Loader2, RefreshCw } from 'lucide-react'
import { Button } from '@/components/ui/button'
import type {
  TopicEventRecord,
  TopicMemberRecord,
  TopicRecord
} from '../../../../shared/topics/topic-schema'
import { archiveTopic, getTopic, postTopicEvent, readTopicEvents } from '@/lib/topic-rpc'
import { TopicView } from './TopicView'
import type { TopicComposerSubmitPayload } from './TopicComposer'

type TopicPaneContainerProps = {
  topicId: string
  participantId?: string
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

async function submitTopicEvent(input: {
  topicId: string
  participantId: string
  payload: TopicComposerSubmitPayload
}): Promise<TopicEventRecord | null> {
  try {
    const result = await postTopicEvent({
      topicId: input.topicId,
      authorKind: 'human',
      authorId: input.participantId,
      kind: input.payload.kind,
      digest: input.payload.digest,
      body: input.payload.body,
      mentions: input.payload.mentions
    })
    return result.event
  } catch {
    return null
  }
}

export function TopicPaneContainer({
  topicId,
  participantId = 'human:owner'
}: TopicPaneContainerProps): React.JSX.Element {
  const [state, setState] = useState<TopicPaneState>({ status: 'loading' })
  const [submitting, setSubmitting] = useState(false)

  const load = useCallback(async () => {
    setState({ status: 'loading' })
    try {
      const [detail, events] = await Promise.all([
        getTopic({ topicId }),
        readTopicEvents({ topicId, participantId, sinceSeq: 0 })
      ])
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
  }, [topicId, participantId])

  useEffect(() => {
    void load()
  }, [load])

  const handlePostEvent = useCallback(
    async (payload: TopicComposerSubmitPayload) => {
      setSubmitting(true)
      const event = await submitTopicEvent({ topicId, participantId, payload })
      setSubmitting(false)
      if (event) {
        setState((prev) =>
          prev.status === 'ready' ? { ...prev, events: [...prev.events, event] } : prev
        )
      }
    },
    [topicId, participantId]
  )

  const handleArchiveTopic = useCallback(
    async (id: string) => {
      const result = await archiveTopic({
        topicId: id,
        summary: 'Topic archived by owner.',
        authorId: participantId
      })
      setState((prev) =>
        prev.status === 'ready'
          ? { ...prev, topic: result.topic, events: [...prev.events, result.event] }
          : prev
      )
    },
    [participantId]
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
      topic={state.topic}
      members={state.members}
      events={state.events}
      submitting={submitting}
      onPostEvent={handlePostEvent}
      onArchiveTopic={handleArchiveTopic}
    />
  )
}
