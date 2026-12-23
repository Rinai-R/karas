import type React from 'react'
import { useState } from 'react'
import { RotateCw } from 'lucide-react'
import { useMountedRef } from '@/hooks/useMountedRef'
import { useTranslate } from '@/i18n/use-translate'
import { Button } from '../../ui/button'
import { SettingsRow } from '../form-controls/SettingsFormControls'

/** The window is created with its material, so a new pick waits for a restart. */
export function WindowMaterialRestartRow(): React.JSX.Element {
  const t = useTranslate()
  const [relaunching, setRelaunching] = useState(false)
  const mountedRef = useMountedRef()

  const relaunch = async (): Promise<void> => {
    setRelaunching(true)
    try {
      await window.api.app.relaunch()
    } catch {
      if (mountedRef.current) {
        setRelaunching(false)
      }
    }
  }

  return (
    <SettingsRow
      label={t('auto.components.settings.TerminalWindowSection.c65bb9ce63', 'Restart required')}
      description={t(
        'settings.windowMaterial.restartDescription',
        'Restart Karas to apply the window material change.'
      )}
      control={
        <Button
          size="sm"
          variant="secondary"
          disabled={relaunching}
          onClick={() => void relaunch()}
        >
          <RotateCw
            className={relaunching ? 'size-3 animate-spin motion-reduce:animate-none' : 'size-3'}
          />
          {relaunching
            ? t('auto.components.settings.TerminalWindowSection.907131d741', 'Restarting…')
            : t('auto.components.settings.TerminalWindowSection.8abdab9f7c', 'Restart now')}
        </Button>
      }
    />
  )
}
