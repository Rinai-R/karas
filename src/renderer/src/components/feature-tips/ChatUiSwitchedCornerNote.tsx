import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, type JSX } from 'react'
import { Trans } from 'react-i18next'
import { Check } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Card, CardDescription, CardTitle } from '@/components/ui/card'
import { NotificationDismissButton } from '@/components/notifications/NotificationDismissButton'
import { i18n } from '@/i18n/i18n'
import { useTranslate } from '@/i18n/use-translate'
import { openChatUiFeatureTipSettings } from './chat-ui-here-actions'

const AUTO_DISMISS_MS = 12_000

export function ChatUiSwitchedCornerNote({
  onClose,
  focusSettings = false
}: {
  onClose: () => void
  focusSettings?: boolean
}): JSX.Element {
  const t = useTranslate()
  const settingsButtonRef = useRef<HTMLButtonElement>(null)

  useLayoutEffect(() => {
    if (focusSettings && document.activeElement === document.body) {
      settingsButtonRef.current?.focus()
    }
  }, [focusSettings])

  const [hovered, setHovered] = useState(false)
  const [focused, setFocused] = useState(false)
  const paused = hovered || focused
  const dismiss = useEffectEvent(onClose)

  useEffect(() => {
    if (paused) {
      return
    }
    const timer = setTimeout(dismiss, AUTO_DISMISS_MS)
    return () => clearTimeout(timer)
  }, [paused])

  const handleOpenSettings = (): void => {
    onClose()
    openChatUiFeatureTipSettings()
  }

  return (
    <Card
      role="status"
      aria-live="polite"
      aria-labelledby="chat-ui-switched-note-heading"
      size="notice"
      className="relative"
      onPointerEnter={() => setHovered(true)}
      onPointerLeave={() => setHovered(false)}
      onFocus={() => setFocused(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) {
          setFocused(false)
        }
      }}
    >
      <div className="space-y-2 p-4">
        <header className="flex items-center gap-2">
          <div className="flex items-center gap-2">
            <span className="flex size-4.5 items-center justify-center rounded-full bg-status-success-background text-status-success">
              <Check className="size-3" />
            </span>
            <CardTitle id="chat-ui-switched-note-heading">
              {t('featureTips.chatUiHere.switchedNoteTitle', 'New agents will open in Chat UI')}
            </CardTitle>
            <NotificationDismissButton
              label={t('featureTips.chatUiHere.dismiss', 'Dismiss')}
              onClick={onClose}
            />
          </div>
        </header>

        <div className="space-y-3">
          <CardDescription>
            <Trans
              i18n={i18n}
              defaults={t(
                'featureTips.chatUiHere.switchedNoteBody',
                'Prefer the terminal? Switch back anytime: search <term>Chat UI</term> in Settings.'
              )}
              components={{ term: <span className="font-medium text-foreground" /> }}
            />
          </CardDescription>
          <div className="flex flex-wrap items-center justify-end gap-2">
            <Button variant="ghost" size="sm" onClick={onClose}>
              {t('featureTips.gotIt', 'Got it')}
            </Button>
            <Button
              ref={settingsButtonRef}
              variant="secondary"
              size="sm"
              onClick={handleOpenSettings}
            >
              {t('featureTips.chatUiHere.openSettings', 'Open Settings')}
            </Button>
          </div>
        </div>
      </div>
    </Card>
  )
}
