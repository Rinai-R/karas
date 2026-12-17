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

export function openTopicRoomTab(topicId: string, fallbackFolderWorkspaceId?: string): void {
  const entityId = `topic:${topicId}`
  const state = useAppStore.getState()
  const workspace =
    getActiveSidebarWorkspaceId(state.activeWorkspaceKey, state.activeWorktreeId) ??
    (fallbackFolderWorkspaceId ? folderWorkspaceKey(fallbackFolderWorkspaceId) : null)
  if (!workspace) {
    return
  }
  const existing = state.unifiedTabsByWorktree[workspace]?.find(
    (tab) => tab.contentType === 'room' && tab.entityId === entityId
  )
  const tabId =
    existing?.id ??
    state.createUnifiedTab(workspace, 'room', {
      entityId,
      label: 'Topic'
    }).id
  const groupId = state.getTab(tabId)?.groupId
  if (groupId) {
    state.focusGroup(workspace, groupId)
  }
  state.activateTab(tabId, { worktreeId: workspace })
  state.setActiveTabType('agent-session', workspace)
}

type SidebarTopicsSectionProps = {
  ownerBotId?: string
  fallbackFolderWorkspaceId?: string
  activeEntityId?: string | null
  onOpenTopic?: (topicId: string) => void
  onOpened?: () => void
}

async function submitCreateTopic(
  ownerBotId: string,
  title: string
): Promise<{ ok: true; summary: TopicSummary } | { ok: false; message: string }> {
  try {
    const created = await createTopic({ ownerBotId, title })
    return {
      ok: true,
      summary: {
        id: created.id,
        ownerBotId: created.ownerBotId,
        title: created.title,
        itemUid: created.itemUid,
        status: created.status,
        latestSeq: 0,
        unreadCount: 0,
        createdAt: created.createdAt,
        updatedAt: created.updatedAt
      }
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
  onOpened
}: SidebarTopicsSectionProps): React.JSX.Element {
  const openTopic = useCallback(
    (topicId: string) => {
      if (onOpenTopic) {
        onOpenTopic(topicId)
        return
      }
      openTopicRoomTab(topicId, fallbackFolderWorkspaceId)
      onOpened?.()
    },
    [fallbackFolderWorkspaceId, onOpenTopic, onOpened]
  )
  const [topics, setTopics] = useState<TopicSummary[]>([])
  const [loading, setLoading] = useState(true)
  const [creating, setCreating] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [title, setTitle] = useState('')
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    void listTopics({ status: 'active' })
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
      .finally(() => {
        if (!cancelled) {
          setLoading(false)
        }
      })
    return () => {
      cancelled = true
    }
  }, [])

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
      if (!trimmed || !ownerBotId || submitting) {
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
      openTopic(outcome.summary.id)
    },
    [ownerBotId, openTopic, submitting, title]
  )

  return (
    <div className="flex flex-col gap-0.5 border-b border-border/60 px-1 py-1.5">
      <div className="flex items-center justify-between px-2 py-0.5">
        <span className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
          Topics
        </span>
        <button
          type="button"
          onClick={handleToggleCreate}
          disabled={!ownerBotId}
          aria-label={creating ? 'Cancel new topic' : 'New topic'}
          title={ownerBotId ? 'New topic' : 'Create a bot first to start a topic'}
          className={cn(
            'inline-flex size-5 items-center justify-center rounded text-muted-foreground',
            'transition-[transform,color,background-color] duration-150 active:scale-[0.97]',
            'hover:bg-accent hover:text-foreground disabled:pointer-events-none disabled:opacity-40'
          )}
        >
          {creating ? <X className="size-3.5" /> : <Plus className="size-3.5" />}
        </button>
      </div>

      {creating ? (
        <form onSubmit={(event) => void handleCreate(event)} className="px-1 pb-1">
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
              'placeholder:text-muted-foreground focus:outline-none focus:ring-1 focus:ring-ring',
              'disabled:opacity-50'
            )}
          />
        </form>
      ) : null}

      {error ? <div className="px-2 py-0.5 text-[11px] text-destructive">{error}</div> : null}

      {!loading && topics.length === 0 && !creating ? (
        <div className="px-2 py-1 text-[11px] text-muted-foreground">No active topics</div>
      ) : null}

      {topics.map((topic) => {
        const isActive = activeEntityId === `topic:${topic.id}`
        return (
          <button
            key={topic.id}
            type="button"
            onClick={() => openTopic(topic.id)}
            className={cn(
              'flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-xs',
              'transition-[transform,color,background-color] duration-150 active:scale-[0.97]',
              isActive
                ? 'bg-accent font-medium text-accent-foreground'
                : 'text-foreground/80 hover:bg-accent/50 hover:text-foreground'
            )}
          >
            <Hash className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="min-w-0 flex-1 truncate">{topic.title}</span>
            {topic.unreadCount > 0 ? (
              <span className="shrink-0 rounded-full bg-foreground px-1.5 py-0.5 text-[10px] font-medium leading-none text-background tabular-nums">
                {topic.unreadCount > 99 ? '99+' : topic.unreadCount}
              </span>
            ) : null}
          </button>
        )
      })}
    </div>
  )
}
