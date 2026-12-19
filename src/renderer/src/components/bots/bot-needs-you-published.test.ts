// @vitest-environment happy-dom
import { renderHook } from '@testing-library/react'
import { expect, it } from 'vitest'
import type { BotRef } from '@/lib/bot-hosts'
import { usePublishedBotNeedsYou, usePublishBotNeedsYou } from './bot-needs-you-published'

it('drops the old badge across hosts and while the panel owns the count', () => {
  const local: BotRef = { hostId: 'local', id: 'shared-id' }
  const remote: BotRef = { hostId: 'runtime:other', id: local.id }
  const publishers = renderHook(() => {
    usePublishBotNeedsYou(local, 3)
    usePublishBotNeedsYou(remote, 7)
  })
  const reader = renderHook<number | null, BotRef | null>(usePublishedBotNeedsYou, {
    initialProps: local
  })
  expect(reader.result.current).toBe(3)
  reader.rerender(null)
  expect(reader.result.current).toBeNull()
  reader.rerender(remote)
  expect(reader.result.current).toBe(7)
  publishers.unmount()
  expect(reader.result.current).toBeNull()
  reader.unmount()
})
