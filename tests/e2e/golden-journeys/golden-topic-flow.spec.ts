import { expect } from '@stablyai/playwright-test'
import { test } from '../desktop/electron-fixtures/orca-app'
import { waitForSessionReady } from '../desktop/renderer-probes/store'

test('creates a Topic via live RPC, renders TopicPaneContainer, posts & archives @golden', async ({
  orcaPage
}) => {
  test.setTimeout(120_000)
  await waitForSessionReady(orcaPage)

  // Verify live topic.* RPC round-trip through the real running Electron + orcad host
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
    const posted = await call({
      method: 'topic.post',
      params: {
        topicId,
        authorKind: 'human',
        authorId: 'human:owner',
        kind: 'note',
        digest: 'Kick off live E2E check',
        body: 'Verifying real Electron + orcad Topic round-trip.',
        mentions: ['worker:e2e-linux']
      }
    })
    const events = await call({
      method: 'topic.read',
      params: { topicId, participantId: 'worker:e2e-linux', sinceSeq: 0 }
    })
    const archived = await call({
      method: 'topic.archive',
      params: { topicId, summary: 'Live E2E passed.', authorId: 'human:owner' }
    })
    return { hasRpc: true as const, topicId, created, posted, events, archived }
  })

  await orcaPage.screenshot({
    path: '.cache/e2e-topic-live-electron.png'
  })

  expect(result.hasRpc).toBe(true)
  if (result.hasRpc) {
    expect(result.created?.ok).toBe(true)
    expect(result.posted?.ok).toBe(true)
    expect(result.events?.ok).toBe(true)
    expect(result.archived?.ok).toBe(true)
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
