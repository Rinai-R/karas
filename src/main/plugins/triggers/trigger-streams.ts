import { z } from 'zod'
import { triggerPrNumberSchema } from '../../../shared/automations/trigger-management'
import { parseGitHubRepositorySlug } from '../../../shared/github/repositories/repository-slug'
import type { PluginTriggerEvent } from '../../../shared/plugins/contributions/plugin-trigger-contribution'
import { lazyZodSchema } from '../../../shared/schema/lazy-zod-schema'
import { rateLimitGuard } from '../../github/api/rate-limit'
import { readGitHubGraphQLResponse } from '../../github/client/check/pr-check-graphql-read'

const responseSchema = lazyZodSchema(() =>
  z.object({
    errors: z.array(z.unknown()).max(0).optional(),
    data: z.object({ repository: z.record(z.string(), z.unknown()) })
  })
)

async function readRepository(
  repository: string,
  signal: AbortSignal,
  query: string,
  variables: string[]
): Promise<Record<string, unknown>> {
  signal.throwIfAborted()
  const target = parseGitHubRepositorySlug(repository)
  if (!target) {
    throw new Error('Expected a GitHub owner/repo')
  }
  target.host = 'github.com'
  if (rateLimitGuard('graphql').blocked) {
    throw new Error('GitHub GraphQL rate limit is low')
  }
  const { payload, failure } = await readGitHubGraphQLResponse(target, { signal }, query, variables)
  signal.throwIfAborted()
  if (failure) {
    throw failure.error
  }
  return responseSchema.parse(payload).data.repository
}

const closedSchema = lazyZodSchema(() => z.object({ closed: z.boolean() }))

export async function isPullRequestClosed(
  repository: string,
  prNumber: number,
  signal: AbortSignal
): Promise<boolean> {
  if (!triggerPrNumberSchema.safeParse(prNumber).success) {
    throw new Error('Invalid pull request number')
  }
  const data = await readRepository(
    repository,
    signal,
    `query($owner: String!, $repo: String!, $number: Int!) {
      repository(owner: $owner, name: $repo) { pullRequest(number: $number) { closed } }
    }`,
    ['-F', `number=${prNumber}`]
  )
  return closedSchema.parse(data.pullRequest).closed
}

// Check transitions need not change a PR's updatedAt, so read every open head independently.
const streamQuery = `query($owner: String!, $repo: String!,
  $issues: String, $closed: String, $open: String,
  $readIssues: Boolean!, $readClosed: Boolean!, $readOpen: Boolean!) {
  repository(owner: $owner, name: $repo) {
    issues(first: 100, after: $issues, orderBy: {field: UPDATED_AT, direction: DESC}) @include(if: $readIssues) {
      nodes { number state updatedAt }
      pageInfo { hasNextPage endCursor }
    }
    closed: pullRequests(states: [CLOSED, MERGED], first: 100, after: $closed,
      orderBy: {field: UPDATED_AT, direction: DESC}) @include(if: $readClosed) {
      nodes { number state updatedAt }
      pageInfo { hasNextPage endCursor }
    }
    open: pullRequests(states: [OPEN], first: 100, after: $open) @include(if: $readOpen) {
      nodes {
        number state updatedAt
        commits(last: 1) { nodes { commit { oid statusCheckRollup { state } } } }
      }
      pageInfo { hasNextPage endCursor }
    }
  }
}`

const pageSchema = lazyZodSchema(() =>
  z.object({
    nodes: z.array(
      z.object({
        number: z.number().int().positive(),
        state: z.enum(['OPEN', 'CLOSED', 'MERGED']),
        updatedAt: z.iso.datetime(),
        commits: z.unknown().optional()
      })
    ),
    pageInfo: z.object({ hasNextPage: z.boolean(), endCursor: z.string().nullable() })
  })
)
const headSchema = lazyZodSchema(() =>
  z.object({
    nodes: z.array(
      z.object({
        commit: z.object({
          oid: z.string().regex(/^[0-9a-f]{40}$/),
          statusCheckRollup: z
            .object({ state: z.enum(['ERROR', 'EXPECTED', 'FAILURE', 'PENDING', 'SUCCESS']) })
            .nullable()
        })
      })
    )
  })
)
const cursorSchema = lazyZodSchema(() => {
  const watermark = z.object({ at: z.number(), keys: z.array(z.string()) })
  return z.object({
    repository: z.string(),
    issues: watermark,
    closed: watermark,
    open: z.record(
      z.string(),
      z.object({
        at: z.number(),
        head: z.string(),
        check: z.string().nullable(),
        revision: z.int()
      })
    )
  })
})

type Cursor = z.infer<typeof cursorSchema>
type Feed = 'issues' | 'closed' | 'open'

function historyWindow(previous?: Cursor['issues']) {
  const seen = new Set(previous?.keys)
  let latest = previous?.at ?? 0
  let keys = seen
  return {
    observe(at: number, key: string) {
      const changed = !previous || at > previous.at || (at === previous.at && !seen.has(key))
      if (at > latest) {
        latest = at
        keys = new Set()
      }
      if (at === latest) {
        keys.add(key)
      }
      return changed
    },
    // Equal timestamps can span pages, including on the first poll.
    cutoff: () => previous?.at ?? latest,
    snapshot: () => ({ at: latest, keys: [...keys].sort() })
  }
}

export async function pollGithub(
  repository: string,
  cursor: string | null,
  signal: AbortSignal,
  source = 'builtin:github-stream',
  selected?: string[]
): Promise<{ cursor: string; events: PluginTriggerEvent[] }> {
  const slug = repository.toLowerCase()
  const saved = cursor === null ? null : cursorSchema.parse(JSON.parse(cursor))
  const previous = saved?.repository === slug ? saved : null
  const windows = {
    issues: historyWindow(previous?.issues),
    closed: historyWindow(previous?.closed)
  }
  const open: Cursor['open'] = {}
  const events: PluginTriggerEvent[] = []
  const pending = new Map<Feed, string | null>([
    ['issues', null],
    ['closed', null],
    ['open', null]
  ])
  while (pending.size) {
    const variables = [
      '-F',
      `readIssues=${pending.has('issues')}`,
      '-F',
      `readClosed=${pending.has('closed')}`,
      '-F',
      `readOpen=${pending.has('open')}`
    ]
    for (const [feed, after] of pending) {
      if (after) {
        variables.push('-f', `${feed}=${after}`)
      }
    }
    const data = await readRepository(repository, signal, streamQuery, variables)
    for (const [feed, after] of pending) {
      const { nodes, pageInfo } = pageSchema.parse(data[feed])
      let more = pageInfo.hasNextPage
      for (const { number, state, updatedAt, commits } of nodes) {
        const at = Date.parse(updatedAt)
        let changed: boolean
        let checkChanged = false
        if (feed === 'open') {
          const old = previous?.open[number]
          const commit = headSchema.parse(commits).nodes[0]?.commit
          const head = commit?.oid ?? ''
          const check = commit?.statusCheckRollup?.state ?? null
          changed = old?.at !== at || old.head !== head
          checkChanged = old?.head !== head || old.check !== check
          const revision = (old?.revision ?? 0) + Number(checkChanged)
          open[number] = { at, head, check, revision }
        } else {
          const window = windows[feed]
          changed = window.observe(at, `${number}:${state}`)
          if (at < window.cutoff()) {
            more = false
          }
        }
        if (!previous || (!changed && !checkChanged)) {
          continue
        }
        const convKey = `github:${slug}#${number}`
        const base = { source, convKey, trusted: true }
        const eventType = feed === 'issues' ? 'issue' : 'pull_request'
        if (changed && (!selected || selected.includes(eventType))) {
          const head = feed === 'open' ? open[number].head : ''
          events.push({
            ...base,
            eventType,
            dedupeKey: `${convKey}:${eventType}:${at}:${state}:${head}`,
            payload: { repository: slug, number, state, updatedAt }
          })
        }
        if (checkChanged && open[number].check && (!selected || selected.includes('check'))) {
          const { head, check, revision } = open[number]
          events.push({
            ...base,
            eventType: 'check',
            dedupeKey: `${convKey}:check:${head}:${check}:${revision}`,
            payload: { repository: slug, number, head, state: check }
          })
        }
      }
      if (!more) {
        pending.delete(feed)
      } else if (!pageInfo.endCursor || pageInfo.endCursor === after) {
        throw new Error('Missing GitHub pagination cursor')
      } else {
        pending.set(feed, pageInfo.endCursor)
      }
    }
  }
  const next: Cursor = {
    repository: slug,
    issues: windows.issues.snapshot(),
    closed: windows.closed.snapshot(),
    open
  }
  return { cursor: JSON.stringify(next), events }
}

export function feishuShadowEvent(
  messageId: string,
  chatId: string,
  text: string,
  source = 'builtin:feishu-stream'
): PluginTriggerEvent {
  const convKey = `feishu:${encodeURIComponent(chatId)}`
  return {
    source,
    eventType: 'message',
    convKey,
    dedupeKey: `${convKey}:${encodeURIComponent(messageId)}`,
    trusted: false,
    payload: { messageId, chatId, text }
  }
}
