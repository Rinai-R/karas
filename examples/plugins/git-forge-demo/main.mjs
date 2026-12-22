function mergeRequestEvent(repo, request) {
  if (!Number.isSafeInteger(request?.iid) || !Number.isFinite(Date.parse(request.updated_at))) {
    throw new Error('Expected a merge request with iid and updated_at')
  }
  const convKey = `${repo}!${request.iid}`
  return {
    eventType: 'merge_request.updated',
    convKey,
    dedupeKey: `${convKey}/${request.updated_at}`,
    payload: { repo, iid: request.iid, title: request.title ?? '', state: request.state ?? '' }
  }
}

export default function activate(orca) {
  orca.triggers.pull('merge-requests', async ({ config, cursor, signal }) => {
    const { baseUrl, repo, state, token } = config
    const url = new URL(baseUrl)
    url.pathname = `${url.pathname.replace(/\/$/, '')}/api/v4/projects/${encodeURIComponent(repo)}/merge_requests`
    url.search = new URLSearchParams({
      state,
      order_by: 'updated_at',
      sort: 'asc',
      per_page: '100'
    })
    const headers = { Accept: 'application/json' }
    if (token) {
      if (url.protocol !== 'https:') {
        throw new Error('An access token requires HTTPS')
      }
      const secret = await orca.secrets.get(token)
      if (!secret) {
        throw new Error('Missing forge token in plugin secrets')
      }
      headers['PRIVATE-TOKEN'] = secret
    }
    // Keep a fixed window while paging, so new updates belong to the next poll.
    const { since, until = new Date().toISOString(), page = '1' } = cursor ? JSON.parse(cursor) : {}
    if (since) {
      url.searchParams.set('updated_after', since)
    }
    url.searchParams.set('updated_before', until)
    url.searchParams.set('page', page)
    const response = await fetch(url, { headers, signal, redirect: 'error' })
    if (!response.ok) {
      throw new Error(`Merge request API returned HTTP ${response.status}`)
    }
    const requests = await response.json()
    const next = response.headers.get('x-next-page')
    return {
      cursor: JSON.stringify(next ? { since, until, page: next } : { since: until }),
      events: requests.map((request) => mergeRequestEvent(repo, request))
    }
  })

  const subscriptions = new Set()
  orca.triggers.push('webhook', ({ config, emit, signal }) => {
    const subscription = { repo: config.repo, emit }
    subscriptions.add(subscription)
    signal.addEventListener('abort', () => subscriptions.delete(subscription), { once: true })
  })
  orca.commands.register('receive-webhook', async (hook) => {
    const repo = hook?.project?.path_with_namespace
    if (hook?.object_kind !== 'merge_request' || typeof repo !== 'string') {
      throw new Error('Expected a merge request webhook with project.path_with_namespace')
    }
    const event = mergeRequestEvent(repo, hook.object_attributes)
    const matching = [...subscriptions].filter((entry) => entry.repo === repo)
    await Promise.all(matching.map(({ emit }) => emit(event, event.dedupeKey)))
    return { subscriptions: matching.length }
  })
}
