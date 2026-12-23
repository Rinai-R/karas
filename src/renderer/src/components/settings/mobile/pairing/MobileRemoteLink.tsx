import { useEffect, useId, useState, type ReactNode } from 'react'
import { Copy, QrCode } from 'lucide-react'
import { Badge } from '@/components/ui/badge'
import { SettingsRow } from '../../form-controls/SettingsFormControls'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { LoadingSpinner } from '@/components/ui/LoadingSpinner'
import { SecuritySurface } from '@/components/ui/security-surface'
import { useClipboardTextCopyFeedback } from '@/hooks/clipboard/use-clipboard-text-copy-feedback'
import { uiDateTimeFormat } from '@/i18n/ui-intl-formatters'
import { useTranslate, type Translate } from '@/i18n/use-translate'
import { DEFAULT_REMOTE_SERVER } from '../../../../../../shared/remote-runtime/remote-link/contract'
import type { RemoteStatus } from '../../../../../../shared/remote-runtime/remote-link/desktop'
import { validateRemoteServer } from '../../../../../../shared/remote-runtime/remote-link/server'
import { useMobileRemoteLink, type InvokeRemoteLink } from './use-mobile-remote-link'

const TIME_FORMAT: Intl.DateTimeFormatOptions = { timeStyle: 'medium' }

function linkError(error: string | undefined, t: Translate): string {
  switch (error ?? '') {
    case 'invalid_code':
      return t(
        'settings.mobile.link.wrongCode',
        'The code didn’t match. Create a new link and scan it again.'
      )
    case 'expired':
      return t('settings.mobile.link.expired', 'This link expired. Generate a new one.')
    case 'storage':
      return t(
        'settings.mobile.link.storage',
        'Secure storage is unavailable. Unlock your keychain and try again.'
      )
    case 'disconnected':
      return t('settings.mobile.link.disconnected', 'Remote access ended. Pair your phone again.')
    default:
      return t(
        'settings.mobile.link.unavailable',
        'Remote access is unavailable. Check the server address and try again.'
      )
  }
}

function connectionLabel(status: RemoteStatus, t: Translate): string {
  switch (status.path) {
    case 'lan':
      return t('settings.mobile.link.lan', 'Connected via LAN')
    case 'p2p':
      return t('settings.mobile.link.direct', 'Connected directly (P2P)')
    case 'turn':
      return t('settings.mobile.link.turn', 'Connected via TURN')
    case 'relay':
      return t('settings.mobile.link.relay', 'Connected via encrypted relay')
    case undefined:
      break
  }
  if (status.state === 'connecting') {
    return t('auto.components.settings.MobilePairingConnectionOptions.connecting', 'Connecting')
  }
  return status.state === 'online'
    ? t('settings.mobile.link.online', 'Online · Waiting for phone')
    : t('settings.mobile.link.connected', 'Connected')
}

function PhoneVerification({
  status,
  busy,
  confirm,
  cancel
}: {
  status: RemoteStatus
  busy: boolean
  confirm: (code: string) => void
  cancel: () => void
}): React.JSX.Element {
  const t = useTranslate()
  const id = useId()
  const [code, setCode] = useState('')
  const [edited, setEdited] = useState(false)
  const { expiresAt, qrDataUrl, pairingUrl } = status
  const { copyText, status: copy } = useClipboardTextCopyFeedback(pairingUrl ?? '')
  const [expired, setExpired] = useState(() => expiresAt != null && expiresAt <= Date.now())
  const invalid = !edited && !busy && status.error === 'invalid_code'
  const ready = !busy && !expired && /^\d{8}$/.test(code)

  useEffect(() => {
    if (expiresAt == null) {
      return
    }
    const timer = window.setTimeout(() => setExpired(true), expiresAt - Date.now())
    return () => window.clearTimeout(timer)
  }, [expiresAt])

  const cancelButton = (
    <Button type="button" size="sm" variant="ghost" onClick={cancel}>
      {t('common.cancel', 'Cancel')}
    </Button>
  )
  if (expired) {
    return (
      <div className="flex items-center gap-2 text-xs">
        <span role="alert">{linkError('expired', t)}</span>
        {cancelButton}
      </div>
    )
  }
  return (
    <form
      className="flex flex-wrap items-center gap-4"
      onSubmit={(event) => {
        event.preventDefault()
        if (ready) {
          setEdited(false)
          confirm(code)
        }
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.stopPropagation()
          cancel()
        }
      }}
    >
      {qrDataUrl ? (
        <img
          src={qrDataUrl}
          alt={t('auto.components.settings.MobilePane.6436e56546', 'QR Code for mobile pairing')}
          className="size-64 max-w-full rounded-md bg-white p-2 [image-rendering:pixelated]"
        />
      ) : null}
      <div className="min-w-0 flex-1 basis-60 space-y-3">
        <p className="text-settings-detail text-muted-foreground">
          {t(
            'settings.mobile.link.scan',
            'Scan or paste the link in Karas Mobile. Enable remote access on your phone, then enter the code it shows.'
          )}
        </p>
        {pairingUrl ? (
          <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
            <Button type="button" size="sm" variant="outline" onClick={() => void copyText()}>
              <Copy />
              <span aria-live="polite">
                {copy === 'copied'
                  ? t('auto.components.mobile.MobilePage.3c1f7168bb', 'Pairing code copied')
                  : t('settings.mobile.link.copy', 'Copy pairing link')}
              </span>
            </Button>
            {expiresAt != null &&
              t('settings.mobile.link.expires', 'Expires at {{time}}', {
                time: uiDateTimeFormat(TIME_FORMAT).format(expiresAt)
              })}
          </div>
        ) : null}
        {copy === 'failed' && (
          <p role="alert" className="text-xs text-destructive">
            {t('auto.components.settings.MobilePane.711231348f', 'Failed to copy pairing code')}
          </p>
        )}
        <div className="space-y-2">
          <Label htmlFor={id}>{t('settings.mobile.link.code', '8-digit phone code')}</Label>
          <Input
            id={id}
            inputMode="numeric"
            autoComplete="off"
            pattern="[0-9]{8}"
            required
            disabled={busy}
            aria-invalid={invalid}
            aria-describedby={invalid ? `${id}-error` : undefined}
            variant="code"
            className="max-w-48"
            value={code}
            onChange={(event) => {
              const digits = event.target.value.replace(/[\s-]/g, '')
              if (/^\d{0,8}$/.test(digits)) {
                setCode(digits)
                setEdited(true)
              }
            }}
          />
          {invalid && (
            <p id={`${id}-error`} role="alert" className="text-xs text-destructive">
              {t(
                'settings.mobile.link.invalidCode',
                'The code didn’t match. Check your phone and try again.'
              )}
            </p>
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="submit" size="sm" disabled={!ready}>
            {busy && <LoadingSpinner />}
            {t('settings.mobile.link.confirm', 'Confirm pairing')}
          </Button>
          {cancelButton}
        </div>
      </div>
    </form>
  )
}

export function MobileRemoteLink({
  invoke,
  children
}: {
  invoke: InvokeRemoteLink
  children: ReactNode
}): React.JSX.Element {
  const t = useTranslate()
  const id = useId()
  const { status, pending, failed, run } = useMobileRemoteLink(invoke)
  const [draft, setDraft] = useState<string | null>(null)
  const [invalid, setInvalid] = useState(false)
  const server = draft ?? (status?.server || DEFAULT_REMOTE_SERVER)
  const pairing = status?.state === 'pairing'
  const active =
    status?.state === 'connected' || status?.state === 'online' || status?.state === 'connecting'
  const starting = pending === 'start'
  const cancel = (): void => void run({ type: 'cancel' })

  function start(): void {
    let origin: string
    try {
      origin = validateRemoteServer(server)
    } catch (error) {
      if (!(error instanceof Error)) {
        throw error
      }
      setInvalid(true)
      return
    }
    setDraft(origin)
    void run({ type: 'start', server: origin })
  }

  return (
    <>
      <div className="border-t border-border">
        <SecuritySurface>
          <section id="mobile-remote-link" aria-labelledby={`${id}-title`}>
            <SettingsRow
              label={t('settings.mobile.link.title', 'Remote access')}
              labelId={`${id}-title`}
              labelAccessory={
                <span role="status">
                  {!failed && active && (
                    <Badge variant="outline">{connectionLabel(status, t)}</Badge>
                  )}
                </span>
              }
              description={t(
                'settings.mobile.link.description',
                'Pair without an account. Your phone tries LAN first, then a direct or relayed connection.'
              )}
              className="border-t-0!"
              control={null}
            />
            <div className="space-y-3 pb-4">
              {failed ? (
                <div className="flex items-center gap-2">
                  <p role="alert" className="text-xs text-destructive">
                    {linkError(undefined, t)}
                  </p>
                  <Button variant="outline" size="sm" onClick={() => void run({ type: 'status' })}>
                    {t('common.retry', 'Retry')}
                  </Button>
                </div>
              ) : !status || pending === 'cancel' ? (
                <LoadingSpinner className="size-4" />
              ) : active || pairing ? (
                <>
                  <p className="break-all font-mono text-xs text-muted-foreground">
                    {status.server}
                  </p>
                  {pairing ? (
                    <PhoneVerification
                      key={status.pairingUrl}
                      status={status}
                      busy={pending === 'confirm'}
                      confirm={(code) => void run({ type: 'confirm', code })}
                      cancel={cancel}
                    />
                  ) : (
                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={pending !== null}
                        onClick={() => void run({ type: 'disconnect' })}
                      >
                        {pending === 'disconnect' && <LoadingSpinner />}
                        {t('settings.mobile.link.revoke', 'Revoke remote access')}
                      </Button>
                      <p className="text-xs text-muted-foreground">
                        {t(
                          'settings.mobile.link.remaining',
                          'To remove LAN access too, revoke the phone under Paired devices.'
                        )}
                      </p>
                    </div>
                  )}
                </>
              ) : (
                <form
                  className="space-y-2"
                  onSubmit={(event) => {
                    event.preventDefault()
                    start()
                  }}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <Input
                      id={id}
                      aria-label={t('settings.mobile.link.server', 'Pairing server')}
                      variant="code"
                      className="min-w-0 flex-1 basis-56"
                      autoComplete="off"
                      spellCheck={false}
                      inputMode="url"
                      value={server}
                      disabled={starting}
                      aria-invalid={invalid}
                      aria-describedby={invalid ? `${id}-error` : undefined}
                      onChange={(event) => {
                        setDraft(event.target.value)
                        setInvalid(false)
                      }}
                    />
                    <Button
                      type="submit"
                      variant="outline"
                      size="sm"
                      disabled={starting || !server.trim()}
                    >
                      {starting ? <LoadingSpinner /> : <QrCode />}
                      {t('settings.mobile.link.start', 'Create remote link')}
                    </Button>
                    {starting && (
                      <Button type="button" variant="ghost" size="sm" onClick={cancel}>
                        {t('common.cancel', 'Cancel')}
                      </Button>
                    )}
                  </div>
                  {invalid ? (
                    <p id={`${id}-error`} role="alert" className="text-xs text-destructive">
                      {t(
                        'settings.mobile.link.invalidServer',
                        'Enter an HTTPS server address without a path or credentials.'
                      )}
                    </p>
                  ) : (
                    status.state === 'error' &&
                    !starting && (
                      <p role="alert" className="text-xs text-destructive">
                        {linkError(status.error, t)}
                      </p>
                    )
                  )}
                </form>
              )}
            </div>
          </section>
        </SecuritySurface>
      </div>
      {/* Starting remote pairing rotates the LAN code. Discard its UI and any sign-in prompts. */}
      {!starting && (!pairing || failed) && (status || failed) ? children : null}
    </>
  )
}
