import React, { useCallback, useEffect, useState } from 'react'
import { Hash, Plus, X } from 'lucide-react'
import { cn } from '@/lib/class-names'
import { createTopic, listTopics } from '@/lib/topic-rpc'
import type { TopicSummary } from '../../../../shared/topics/topic-schema'
import { useAppStore } from '@/store'
import {
  folderWorkspaceKey,
  getActiveSidebarWorkspaceId
} from '../../../../shared/workspace/identity/workspace-scope'

/** Opens or activates a Topic's room tab inside its owner bot's workspace, keeping the Topic's real title on the tab. */
export function openTopicRoomTab(
  topicId: string,
  fallbackFolderWorkspaceId?: string,
  title?: string
): void {
  const entityId = `topic:${topicId}`
  const state = useAppStore.getState()
  const workspace =
    (fallbackFolderWorkspaceId ? folderWorkspaceKey(fallbackFolderWorkspaceId) : null) ??
    getActiveSidebarWorkspaceId(state.activeWorkspaceKey, state.activeWorktreeId)
  if (!workspace) {
    return
  }
  const existing = state.unifiedTabsByWorktree[workspace]?.find(
    (tab) => tab.contentType === 'room' && tab.entityId === entityId
  )
  const label = title?.trim() || 'Topic'
  const tabId =
    existing?.id ??
    state.createUnifiedTab(workspace, 'room', {
      entityId,
      label
    }).id
  if (existing && title?.trim() && existing.label !== label) {
    state.setTabLabel?.(tabId, label)
  }
  if (state.activeWorkspaceKey !== workspace) {
    state.setActiveWorktree(workspace)
  }
  const groupId = state.getTab(tabId)?.groupId
  if (groupId) {
    state.focusGroup(workspace, groupId)
  }
  state.activateTab(tabId, { worktreeId: workspace })
  state.setActiveTabType('agent-session', workspace)
}

type SidebarTopicsSectionProps = {
  ownerBotId: string
  fallbackFolderWorkspaceId?: string
  activeEntityId?: string | null
  onOpenTopic?: (topicId: string) => void
  onOpened?: () => void
  /** Compact mode nested inside a single Bot's sidebar tree. */
  nested?: boolean
}

async function submitCreateTopic(
  ownerBotId: string,
  title: string
): Promise<{ ok: true; summary: TopicSummary } | { ok: false; message: string }> {
  try {
    const created = await createTopic({ ownerBotId, title })
    return {
      ok: true,
      summary: { ...created, latestSeq: 0, unreadCount: 0 }
    }
  } catch (err: unknown) {
    return { ok: false, message: err instanceof Error ? err.message : 'Failed to create topic' }
  }
}

export function SidebarTopicsSection({
  ownerBotId,
  fallbackFolderWorkspaceId,
  activeEntityId,
  onOpenTopic,
  onOpened,
  nested = false
}: SidebarTopicsSectionProps): React.JSX.Element {
  const openTopic = useCallback(
    (topic: Pick<TopicSummary, 'id' | 'title'>) => {
      if (onOpenTopic) {
        onOpenTopic(topic.id)
        return
      }
      openTopicRoomTab(topic.id, fallbackFolderWorkspaceId, topic.title)
      onOpened?.()
    },
    [fallbackFolderWorkspaceId, onOpenTopic, onOpened]
  )
  const [topics, setTopics] = useState<TopicSummary[]>([])
  const [creating, setCreating] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [title, setTitle] = useState('')
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    void listTopics({ ownerBotId, status: 'active' })
      .then((rows) => {
        if (!cancelled) {
          setTopics(rows)
          setError(null)
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Failed to load topics')
        }
      })
    return () => {
      cancelled = true
    }
  }, [ownerBotId])

  const handleToggleCreate = useCallback(() => {
    setCreating((prev) => {
      if (prev) {
        setTitle('')
        setError(null)
      }
      return !prev
    })
  }, [])

  const handleCreate = useCallback(
    async (event: React.FormEvent<HTMLFormElement>) => {
      event.preventDefault()
      const trimmed = title.trim()
      if (!trimmed || submitting) {
        return
      }
      setSubmitting(true)
      setError(null)
      const outcome = await submitCreateTopic(ownerBotId, trimmed)
      setSubmitting(false)
      if (!outcome.ok) {
        setError(outcome.message)
        return
      }
      setTopics((prev) => [outcome.summary, ...prev])
      setTitle('')
      setCreating(false)
      openTopic(outcome.summary)
    },
    [ownerBotId, openTopic, submitting, title]
  )

  const compact = nested && !creating && !error && topics.length === 0
  return (
    <div
      data-slot="sidebar-topics-section"
      className={cn(
        'flex flex-col gap-0.5',
        nested ? 'group/topics relative' : 'border-b border-border/60 px-1 py-1.5'
      )}
    >
      <div
        className={cn(
          'flex items-center justify-between',
          compact
            ? 'h-6 group-[:has(+_*)]/topics:absolute group-[:has(+_*)]/topics:-left-5'
            : nested
              ? 'absolute -left-5 top-1'
              : 'px-1.5 py-0.5'
        )}
      >
        {!nested && (
          <span className="text-3xs font-semibold tracking-wider text-muted-foreground uppercase">
            Topics
          </span>
        )}
        <button
          type="button"
          onClick={handleToggleCreate}
          aria-label={creating ? 'Cancel new topic' : 'New topic'}
          title="New topic"
          className={cn(
            'inline-flex size-4.5 cursor-pointer items-center justify-center rounded text-muted-foreground',
            'transition-[transform,color,background-color] duration-150 active:scale-[0.97]',
            'hover:bg-accent hover:text-foreground'
          )}
        >
          {creating ? <X className="size-3" /> : <Plus className="size-3" />}
        </button>
      </div>

      {creating ? (
        <form onSubmit={(event) => void handleCreate(event)} className="px-0.5 pb-1">
          <input
            type="text"
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Escape') {
                setCreating(false)
                setTitle('')
                setError(null)
              }
            }}
            placeholder="Topic title..."
            autoFocus
            disabled={submitting}
            className={cn(
              'h-7 w-full rounded-md border border-border bg-background px-2 text-xs text-foreground',
              'placeholder:text-muted-foreground focus:ring-1 focus:ring-ring focus:outline-none',
              'disabled:opacity-50'
            )}
          />
        </form>
      ) : null}

      {error ? <div className="px-1.5 py-0.5 text-2xs text-destructive">{error}</div> : null}

      {topics.map((topic) => {
        const isActive = activeEntityId === `topic:${topic.id}`
        const unread = topic.unreadCount > 0 && !isActive
        return (
          <button
            key={topic.id}
            type="button"
            data-slot="sidebar-topic-row"
            onClick={() => openTopic(topic)}
            className={cn(
              'flex w-full cursor-pointer items-center gap-1.5 rounded-md px-1.5 py-1 text-left text-xs',
              'transition-[transform,color,background-color] duration-150 active:scale-[0.98]',
              isActive
                ? 'bg-accent font-medium text-accent-foreground'
                : unread
                  ? 'font-semibold text-foreground hover:bg-accent/50'
                  : 'text-muted-foreground hover:bg-accent/50 hover:text-foreground'
            )}
          >
            <Hash className="size-3 shrink-0 text-muted-foreground" aria-hidden="true" />
            <span className="min-w-0 flex-1 truncate">{topic.title}</span>
            {unread ? (
              <span className="shrink-0 text-3xs font-medium text-muted-foreground tabular-nums">
                {topic.unreadCount > 99 ? '99+' : topic.unreadCount}
              </span>
            ) : null}
          </button>
        )
      })}
    </div>
  )
}
