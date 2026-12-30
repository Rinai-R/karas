import { expect, it } from 'vitest'
import { saveBot } from './bots'
import type { Bot, Home } from './types'

const nori: Bot = {
  id: 'nori',
  name: 'Nori',
  mascot: 'A1',
  color: '',
  photo: true,
  glyph: 'N',
  prompt: 'Looks after the shop.',
  home: null
}

/** A computer with one bot, and what it was asked to save. */
function desk() {
  const saved: object[] = []
  const has = (bot: Bot): Home => ({
    computer: '',
    online: true,
    agents: [],
    folders: [],
    bots: [bot],
    sessions: [],
    topics: []
  })
  const computer = {
    home: has(nori),
    ask: async <T>(_: string, params: object = {}): Promise<T> => {
      saved.push(JSON.parse(JSON.stringify(params)) as object)
      return undefined as T
    }
  }
  return { computer, saved, changeThere: (change: Partial<Bot>) => (computer.home = has({ ...nori, ...change })) }
}

it('keeps what was changed on the computer while a part of the bot was edited', async () => {
  const { computer, saved, changeThere } = desk()
  changeThere({ prompt: 'Looks after the garden.' })
  await saveBot(computer, 'nori', { name: ' Nori 2 ' })
  changeThere({ name: 'Mori' })
  await saveBot(computer, 'nori', { prompt: '' })
  // No face is sent, so a picture of the user's own stays.
  expect(saved).toEqual([
    { id: 'nori', name: 'Nori 2', prompt: 'Looks after the garden.' },
    { id: 'nori', name: 'Mori', prompt: '' }
  ])
})

it('sends a face that was picked, and all of a new bot', async () => {
  const { computer, saved } = desk()
  await saveBot(computer, 'nori', { mascot: 'K2' })
  await saveBot(computer, undefined, { name: 'Moss', mascot: 'A1' })
  expect(saved).toEqual([
    { id: 'nori', name: 'Nori', prompt: 'Looks after the shop.', mascot: 'K2' },
    { name: 'Moss', prompt: '', mascot: 'A1' }
  ])
})
