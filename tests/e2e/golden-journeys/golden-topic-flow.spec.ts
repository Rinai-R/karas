import { writeFileSync } from 'node:fs'
import path from 'node:path'
import { expect, type Locator, type Page } from '@stablyai/playwright-test'
import { z } from 'zod'
import { folderWorkspaceKey } from '../../../src/shared/workspace/identity/workspace-scope'
import { test } from '../desktop/electron-fixtures/orca-app'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

test('creates a Topic via live RPC, renders TopicPaneContainer, posts & archives @golden', async ({
  orcaPage
}) => {
  await waitForSessionReady(orcaPage)

  // Verify live topic.* RPC round-trip through the real running Electron + karasd host
  const result = await orcaPage.evaluate(async () => {
    type RpcCall = (req: {
      method: string
      params?: unknown
    }) => Promise<{ ok: boolean; result?: unknown; error?: unknown }>
    const runtimeApi = (window as unknown as { api?: { runtime?: { call?: RpcCall } } }).api
      ?.runtime
    if (!runtimeApi?.call) {
      return { hasRpc: false as const }
    }
    const call = runtimeApi.call
    const created = await call({
      method: 'topic.create',
      params: { ownerBotId: 'bot:e2e-owner', title: 'E2E Live Topic Verification' }
    })
    if (!created.ok || !created.result || typeof created.result !== 'object') {
      return { hasRpc: true as const, created }
    }
    const topicId = (created.result as { id: string }).id
    await call({
      method: 'topic.members.add',
      params: {
        topicId,
        participantKind: 'worker',
        hostId: 'linux-ci-01',
        participantId: 'worker:e2e-linux',
        roleLabel: 'Linux E2E Worker',
        wakeable: true
      }
    })
    // The window posts as the person; the request names no author.
    const posted = await call({
      method: 'topic.post',
      params: {
        topicId,
        kind: 'note',
        digest: 'Kick off live E2E check',
        body: 'Verifying real Electron + karasd Topic round-trip.',
        mentions: ['worker:e2e-linux']
      }
    })
    const question = await call({
      method: 'topic.post',
      params: { topicId, kind: 'question', digest: 'Pin X11?', body: '' }
    })
    const questionSeq =
      question.ok && question.result && typeof question.result === 'object'
        ? Number(Reflect.get(Reflect.get(question.result, 'event') ?? {}, 'seq'))
        : 0
    const openBefore = await call({ method: 'topic.digest', params: { topicId } })
    const decided = await call({
      method: 'topic.post',
      params: { topicId, kind: 'decision', digest: 'Pin X11', body: '', resolvesSeq: questionSeq }
    })
    const decidedAgain = await call({
      method: 'topic.post',
      params: { topicId, kind: 'decision', digest: 'Again', body: '', resolvesSeq: questionSeq }
    })
    const openAfter = await call({ method: 'topic.digest', params: { topicId } })
    const events = await call({ method: 'topic.read', params: { topicId, sinceSeq: 0 } })
    const status = await call({ method: 'topic.status', params: {} })
    const listed = await call({ method: 'topic.list', params: {} })
    const archived = await call({
      method: 'topic.archive',
      params: { topicId, summary: 'Live E2E passed.' }
    })
    const afterArchive = await call({
      method: 'topic.post',
      params: { topicId, kind: 'note', digest: 'Too late', body: '' }
    })
    return {
      hasRpc: true as const,
      topicId,
      created,
      posted,
      questionSeq,
      openBefore,
      decided,
      decidedAgain,
      openAfter,
      events,
      status,
      listed,
      archived,
      afterArchive
    }
  })

  expect(result.hasRpc).toBe(true)
  if (result.hasRpc) {
    expect(result.created?.ok).toBe(true)
    expect(result.posted?.ok).toBe(true)
    // The window posts as the person; the worker is on another host, so it is reported, not dropped.
    expect(result.posted?.result).toMatchObject({
      event: { authorKind: 'human', authorId: 'human:owner' },
      wakes: [
        { participantId: 'worker:e2e-linux', woken: false, reason: 'unreachable', retryable: true }
      ]
    })
    // A decision settles its question once; the digest shows it open, then settled.
    expect(result.openBefore?.result).toMatchObject({
      openQuestions: [{ seq: result.questionSeq, digest: 'Pin X11?' }]
    })
    expect(result.decided?.result).toMatchObject({ event: { resolvesSeq: result.questionSeq } })
    expect(result.decidedAgain?.ok).toBe(false)
    expect(result.openAfter?.result).toMatchObject({
      openQuestions: [],
      decisions: [{ digest: 'Pin X11', resolvesSeq: result.questionSeq }]
    })
    // The window reads as the person: every post is there, and the person has nothing unseen.
    expect(result.events?.result).toMatchObject({
      events: expect.arrayContaining([expect.objectContaining({ kind: 'decision' })])
    })
    expect(result.status?.result).toMatchObject({ participantId: 'human:owner' })
    // The person posted it, so it is not unread for them.
    expect(result.listed?.result).toEqual(
      expect.arrayContaining([expect.objectContaining({ id: result.topicId, unreadCount: 0 })])
    )
    expect(result.archived?.ok).toBe(true)
    expect(result.afterArchive?.ok).toBe(false)
  }

  // Regression: window-material with 100% opaque chrome (no data-window-chrome-translucent)
  // must keep flush seams (--shell-card-inset: 0px, --shell-card-radius: 0px) so wallpaper never bleeds through.
  const seamStyles = await orcaPage.evaluate(() => {
    const root = document.documentElement
    const prevMaterial = root.getAttribute('data-window-material')
    const prevTranslucent = root.getAttribute('data-window-chrome-translucent')
    root.setAttribute('data-window-material', 'under-window')
    root.removeAttribute('data-window-chrome-translucent')
    const frame = document.querySelector<HTMLElement>('.app-shell-frame[data-shell-card]')
    const computed = frame ? getComputedStyle(frame) : null
    const styles = computed
      ? {
          inset: computed.getPropertyValue('--shell-card-inset').trim(),
          radius: computed.getPropertyValue('--shell-card-radius').trim()
        }
      : null
    if (prevMaterial === null) {
      root.removeAttribute('data-window-material')
    } else {
      root.setAttribute('data-window-material', prevMaterial)
    }
    if (prevTranslucent !== null) {
      root.setAttribute('data-window-chrome-translucent', prevTranslucent)
    }
    return styles
  })
  if (seamStyles) {
    expect(seamStyles.inset).toBe('0px')
    expect(seamStyles.radius).toBe('0px')
  }
})

async function callHost(page: Page, method: string, params?: Record<string, unknown>) {
  return page.evaluate(
    async (request) => {
      const response = await window.api.runtime.call(request)
      if (!response.ok) {
        throw new Error(`${request.method}: ${response.error.message}`)
      }
      return response.result
    },
    { method, params }
  )
}

async function capture(surface: Locator, name: string) {
  const dir = process.env.KARAS_TOPIC_EVIDENCE_DIR
  if (dir) {
    await surface.screenshot({
      path: path.join(dir, `${name}.png`),
      animations: 'disabled',
      scale: 'css'
    })
  }
}

test('paired wake status, member controls, linked Item progress and archive @golden', async ({
  orcaPage: page,
  electronApp
}, testInfo) => {
  const win = await electronApp.browserWindow(page)
  try {
    await win.evaluate((window) => window.setContentSize(1360, 900))
    await expect.poll(() => page.evaluate(() => [innerWidth, innerHeight])).toEqual([1360, 900])
  } finally {
    await win.dispose()
  }
  await waitForSessionReady(page)
  const windows = process.platform === 'win32'
  const wrapper = testInfo.outputPath(windows ? 'pi.cmd' : 'pi')
  const script = path.join(
    process.cwd(),
    'tests',
    'e2e',
    'fixtures',
    'structured-pi-openui-stub.cjs'
  )
  const command = `"${process.execPath}" "${script}" "${testInfo.outputDir}"`
  writeFileSync(
    wrapper,
    windows ? `@echo off\r\n${command} %*\r\n` : `#!/bin/sh\nexec ${command} "$@"\n`,
    { mode: 0o755 }
  )
  await page.evaluate(async (file) => {
    const store = window.__store!.getState()
    await store.updateSettings({
      uiLanguage: 'en',
      theme: 'light',
      nativeChatProviders: { claude: true, codex: true, pi: true },
      agentCmdOverrides: { pi: `"${file}"` }
    })
  }, wrapper)
  const { bot: owner } = z
    .object({ bot: z.object({ id: z.string(), folderWorkspaceId: z.string() }) })
    .parse(await callHost(page, 'bots.create', { name: 'Release team', agent: 'pi' }))
  const listing = z.object({
    bots: z.array(z.object({ id: z.string(), chatSessionId: z.string().nullish() }))
  })
  await expect
    .poll(
      async () => {
        const { bots } = listing.parse(await callHost(page, 'bots.list'))
        return bots.find((bot) => bot.id === owner.id)?.chatSessionId
      },
      { timeout: 30_000 }
    )
    .toBeTruthy()

  const title = 'Release readiness'
  const participantId = 'term_build'
  const { id: topicId } = z
    .object({ id: z.string() })
    .parse(await callHost(page, 'topic.create', { title, ownerBotId: owner.id }))
  await callHost(page, 'topic.members.add', {
    topicId,
    participantId,
    participantKind: 'worker',
    hostId: 'runtime:build',
    roleLabel: 'Build worker',
    wakeable: true
  })
  await callHost(page, 'topic.post', {
    topicId,
    kind: 'question',
    digest: 'Which build should we publish?',
    body: '',
    mentions: [participantId]
  })
  await page.evaluate(
    ({ workspace, topicId, title }) => {
      const state = window.__store!.getState()
      const tab = state.createUnifiedTab(workspace, 'room', {
        entityId: `topic:${topicId}`,
        label: title
      })
      state.setActiveView('terminal')
      state.setActiveWorktree(workspace)
      state.focusGroup(workspace, tab.groupId)
      state.activateTab(tab.id, { worktreeId: workspace })
      state.setActiveTabType('agent-session', workspace)
    },
    { workspace: folderWorkspaceKey(owner.folderWorkspaceId), topicId, title }
  )
  const view = page.locator('[data-slot="topic-view"]')
  const panel = view.locator('[data-slot="topic-overview-panel"]')
  const member = panel.locator(`[data-slot="topic-member"][data-participant-id="${participantId}"]`)
  const item = panel.locator('[data-slot="topic-item"]')
  await expect(view).toBeVisible({ timeout: 30_000 })
  if (await view.getByLabel('Show overview panel').isVisible()) {
    await view.getByLabel('Show overview panel').click()
  }
  await expect(member).toContainText(/Offline|Unreachable/)
  await expect(view.locator('[data-slot="topic-wake-budget"]')).toContainText('0/60')
  await capture(panel, '01-pending-wake')
  await member.getByLabel('Retry wake for Build worker').click()
  const retryNotice = page.locator('[data-sonner-toast]').filter({
    hasText: /Could not reach the member|Retry when they reconnect/
  })
  await expect(retryNotice).toBeVisible()
  await retryNotice.getByRole('button', { name: 'Close toast' }).click()
  await expect(retryNotice).toBeHidden()
  await expect(member.getByLabel('Mute Build worker', { exact: true })).toBeEnabled()
  await member.getByLabel('Mute Build worker', { exact: true }).click()
  await expect(member.getByLabel('Unmute Build worker')).toBeVisible()
  const muted = await page.evaluate(
    ({ topicId, participantId }) =>
      window.api.runtime.call({
        method: 'topic.post',
        params: {
          topicId,
          kind: 'note',
          digest: 'Routine check',
          body: '',
          mentions: [participantId]
        }
      }),
    { topicId, participantId }
  )
  expect(muted).toMatchObject({ ok: true, result: { wakes: [{ woken: false, reason: 'muted' }] } })
  await item.getByRole('button', { name: 'Create item' }).click()
  await expect(item.locator('[data-status="planned"]')).toBeVisible()
  await capture(panel, '02-muted-and-linked')
  await item.getByLabel('Unlink item').click()
  await item.getByRole('button', { name: 'Link existing item' }).click()
  await page.getByRole('option').filter({ hasText: title }).click()
  await expect(item.getByLabel('Open item #1')).toBeVisible()
  await member.getByLabel('Unmute Build worker').click()
  await expect(member.getByLabel('Mute Build worker', { exact: true })).toBeVisible()
  const composer = view.locator('[data-slot="topic-composer"]')
  await panel.getByRole('button', { name: /Which build should we publish/ }).click()
  await expect(view.locator('[data-slot="topic-overview-drawer"]')).toHaveCount(0)
  await expect(composer).toContainText('Deciding #1')
  await page.evaluate(() => window.__store!.getState().setSidebarOpen(false))
  await expect(panel).toBeVisible()
  await composer.getByLabel('Topic message').fill('Publish the signed build')
  await composer.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(view.locator('[data-slot="topic-pinned-question"]')).toHaveCount(0)
  await composer.getByRole('button', { name: 'Artifact', exact: true }).click()
  await composer.getByLabel('Topic message').fill('Release manifest')
  await composer.getByLabel('Artifact paths').fill('dist/manifest.json')
  await composer.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(view.locator('[data-slot="topic-event-artifacts"]')).toContainText('manifest.json')
  const { events } = z
    .object({
      events: z.array(
        z.object({ kind: z.string(), data: z.object({ text: z.string().optional() }) })
      )
    })
    .parse(await callHost(page, 'bots.items.owner.show', { botId: owner.id, item: '1' }))
  const progress = events
    .filter((event) => event.kind === 'commented')
    .map((event) => event.data.text)
  expect(progress).toEqual([
    expect.stringContaining('Publish the signed build'),
    expect.stringContaining('dist/manifest.json')
  ])
  await capture(view, '03-item-progress')
  await view.getByRole('button', { name: 'Archive', exact: true }).click()
  const bubble = view.locator('[data-slot="topic-event-row"][data-kind="summary"]')
  const preview = panel.locator('[data-slot="topic-archive-markdown"]')
  for (const surface of [bubble, preview]) {
    await expect(surface.getByRole('heading', { name: title })).toBeVisible()
    await expect(surface.getByRole('heading', { name: 'Decisions' })).toHaveCount(1)
    await expect(surface).toContainText(
      'Which build should we publish? → #3 Publish the signed build'
    )
    await expect(surface).toContainText('dist/manifest.json')
    for (const name of ['You', 'Release team', 'Build worker']) {
      await expect(surface.getByText(name, { exact: true })).toBeVisible()
    }
    await expect(surface).not.toContainText(owner.id)
    await expect(surface).not.toContainText(/Routine check|human:owner|term\\?_build|## |# Release/)
  }
  await expect(panel.getByRole('button', { name: 'Copy Markdown' })).toBeVisible()
  await capture(view, '04-archive')
  await item.getByLabel('Open item #1').click()
  const detail = page.locator('[data-bot-item-focus-home]:visible')
  await expect(detail.getByRole('heading', { name: `#1 ${title}` })).toBeVisible()
  await expect(detail).toContainText('Publish the signed build')
  await expect(detail).toContainText('dist/manifest.json')
  await capture(detail, '05-linked-item')
})
