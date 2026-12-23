import { expect, it, vi } from 'vitest'
import type { Translate } from '../i18n/mobile-i18n'
import { newBotCreateParams } from './use-create-mobile-bot'

vi.mock('./MobileNewBotPickers', () => ({ isOlderHostPurposeRefusal: vi.fn() }))
vi.mock('../platform/haptics/haptics', () => ({ triggerSuccess: vi.fn(), triggerError: vi.fn() }))

const t: Translate = (_key, fallback) => fallback
const draft = {
  name: 'Review',
  purpose: '',
  agent: 'claude' as const,
  avatar: 'mascot:D1',
  surface: 'tui' as const
}

it('carries the terminal choice for a blank bot and for an imported bot', () => {
  expect(newBotCreateParams(draft, true, undefined, t)).toMatchObject({ surface: 'tui' })
  const imported = {
    name: 'Imported',
    importFrom: { app: 'export' as const, path: '/export', name: 'Source' }
  }
  expect(newBotCreateParams(draft, true, imported, t)).toEqual({
    ...imported,
    agent: draft.agent,
    avatar: draft.avatar,
    surface: 'tui'
  })
})

it('uses the reviewed surface and preserves the offer identity and launch choices', () => {
  const proposal = {
    name: 'Prototype',
    purpose: 'Review changes',
    surface: 'chat' as const,
    agent: draft.agent,
    launch: { model: 'large' }
  }
  const fromOffer = { botId: 'proposer', offerId: 'offer' }
  const edited = { ...draft, proposal, seed: { proposal, fromOffer, origin: 'Proposed' } }
  expect(newBotCreateParams(edited, true, undefined, t)).toMatchObject({
    name: draft.name,
    surface: 'tui',
    fromOffer,
    launch: proposal.launch,
    seed: { purpose: proposal.purpose }
  })
})

it('omits the surface on an older Chat-only host', () => {
  const legacy = { ...draft, surface: undefined, purpose: 'Review changes' }
  expect(newBotCreateParams(legacy, false, undefined, t)).not.toHaveProperty('surface')
})
