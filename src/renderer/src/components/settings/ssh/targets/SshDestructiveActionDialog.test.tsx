// @vitest-environment happy-dom

import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'
import { TooltipProvider } from '@/components/ui/tooltip'
import { SshDestructiveActionDialog } from './SshDestructiveActionDialog'

afterEach(cleanup)

it('focuses cancel first and blocks dismissal and repeat removal while a host is being removed', async () => {
  const onConfirm = vi.fn()
  const onOpenChange = vi.fn()
  const dialog = (busy: boolean) => (
    <TooltipProvider>
      <SshDestructiveActionDialog
        open
        title="Remove SSH host"
        description="Active remote terminals will end."
        targetLabel="build.example.test"
        actionLabel="Remove"
        busyLabel="Removing"
        isBusy={busy}
        onConfirm={onConfirm}
        onOpenChange={onOpenChange}
      />
    </TooltipProvider>
  )
  const { rerender } = render(dialog(false))
  const cancel = screen.getByRole('button', { name: 'Cancel' })
  await waitFor(() => expect(document.activeElement).toBe(cancel))
  fireEvent.click(screen.getByRole('button', { name: 'Remove' }))
  rerender(dialog(true))
  fireEvent.click(screen.getByRole('button', { name: 'Removing' }))
  fireEvent.click(cancel)
  fireEvent.keyDown(document, { key: 'Escape' })
  expect(onConfirm).toHaveBeenCalledTimes(1)
  expect(onOpenChange).not.toHaveBeenCalled()
  expect(screen.getByText('build.example.test')).toBeTruthy()
})
