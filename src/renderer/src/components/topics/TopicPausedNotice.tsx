import { PauseCircle } from 'lucide-react'
import { TOPIC_WAKE_BUDGET } from '../../../../shared/topics/topic-schema'

/** Shown while a Topic's wake budget is used up; the person's next post refills it. */
export function TopicPausedNotice(): React.JSX.Element {
  return (
    <div
      role="status"
      data-slot="topic-paused-notice"
      className="flex shrink-0 items-center gap-2 border-b border-border px-4 py-2 text-xs text-muted-foreground"
    >
      <PauseCircle className="size-3.5 shrink-0" aria-hidden="true" />
      <span>
        Agents went back and forth {TOPIC_WAKE_BUDGET} times, so nobody is woken for now. Post to
        let them continue.
      </span>
    </div>
  )
}
