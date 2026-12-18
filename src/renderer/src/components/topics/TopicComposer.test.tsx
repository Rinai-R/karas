// @vitest-environment happy-dom
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { TopicMemberRecord } from '../../../../shared/topics/topic-schema'
import { TopicComposer } from './TopicComposer'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

const MEMBERS: TopicMemberRecord[] = [
  {
    topicId: 'topic_1',
    participantKind: 'human',
    hostId: 'local',
    participantId: 'human:owner',
    wakeable: false,
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    announcedSeq: 0,
    joinedAt: '2026-12-18T00:00:00Z'
  },
  {
    topicId: 'topic_1',
    participantKind: 'bot',
    hostId: 'local',
    participantId: 'bot-lead',
    roleLabel: 'Release Lead',
    wakeable: true,
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    announcedSeq: 0,
    joinedAt: '2026-12-18T00:00:00Z'
  },
  {
    topicId: 'topic_1',
    participantKind: 'worker',
    hostId: 'local',
    participantId: 'worker-linux',
    roleLabel: 'Linux E2E',
    wakeable: true,
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    announcedSeq: 0,
    joinedAt: '2026-12-18T00:00:00Z'
  },
  {
    topicId: 'topic_1',
    participantKind: 'bot',
    hostId: 'gpu-box',
    participantId: 'bot-infra',
    roleLabel: 'Infra',
    wakeable: false,
    lastReadSeq: 0,
    lastNotifiedSeq: 0,
    announcedSeq: 0,
    joinedAt: '2026-12-18T00:00:00Z'
  }
]

const resolveName = (member: TopicMemberRecord): string => member.roleLabel ?? member.participantId

describe('TopicComposer', () => {
  it('consumes trigger @, selects highlighted wakeable member on Enter without submitting, and sends clean text', async () => {
    const onSubmit = vi.fn().mockResolvedValue(true)
    render(<TopicComposer members={MEMBERS} resolveName={resolveName} onSubmit={onSubmit} />)
    const box = screen.getByLabelText('Topic message')

    const notPrevented = fireEvent.keyDown(box, { key: '@' })
    expect(notPrevented).toBe(false)
    expect(screen.getByRole('listbox', { name: 'Mention a topic member' })).toBeTruthy()

    // ArrowDown moves highlight from Release Lead to Linux E2E; Enter picks it rather than submitting.
    fireEvent.keyDown(box, { key: 'ArrowDown' })
    fireEvent.keyDown(box, { key: 'Enter' })
    expect(onSubmit).not.toHaveBeenCalled()
    expect(screen.queryByRole('listbox')).toBeNull()
    expect(screen.getByText('Will wake Linux E2E')).toBeTruthy()

    fireEvent.change(box, { target: { value: 'Rerun on X11' } })
    fireEvent.keyDown(box, { key: 'Enter' })

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(onSubmit).toHaveBeenCalledWith({
      kind: 'note',
      digest: 'Rerun on X11',
      body: '',
      mentions: ['worker-linux']
    })
    await waitFor(() =>
      expect(screen.getByLabelText<HTMLTextAreaElement>('Topic message').value).toBe('')
    )
  })

  it('ignores Enter while IME composition is active (keyCode 229)', () => {
    const onSubmit = vi.fn()
    render(<TopicComposer members={MEMBERS} resolveName={resolveName} onSubmit={onSubmit} />)
    const box = screen.getByLabelText('Topic message')
    fireEvent.change(box, { target: { value: '中文输入' } })
    fireEvent.keyDown(box, { key: 'Enter', keyCode: 229 })
    expect(onSubmit).not.toHaveBeenCalled()
  })

  it('preserves draft, mentions, and resolving question when submission fails', async () => {
    const onSubmit = vi.fn().mockResolvedValue(false)
    const onClearResolving = vi.fn()
    render(
      <TopicComposer
        members={MEMBERS}
        resolveName={resolveName}
        resolvingQuestion={{ seq: 3, authorId: 'worker-linux', digest: 'Pin X11?', asksYou: true }}
        onClearResolvingQuestion={onClearResolving}
        onSubmit={onSubmit}
      />
    )
    const box = screen.getByLabelText<HTMLTextAreaElement>('Topic message')
    fireEvent.click(screen.getByLabelText('Toggle mention picker'))
    fireEvent.click(screen.getByRole('option', { name: /Release Lead/ }))
    fireEvent.change(box, { target: { value: 'Pin X11 for 1.5' } })
    fireEvent.click(screen.getByLabelText('Send'))

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1))
    expect(box.value).toBe('Pin X11 for 1.5')
    expect(screen.getByText('Will wake Release Lead')).toBeTruthy()
    expect(onClearResolving).not.toHaveBeenCalled()
  })
})
