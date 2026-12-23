import { useEffect, useState } from 'react'
import { toast } from 'sonner'
import {
  APP_ICON_OPTIONS,
  CUSTOM_APP_ICON_ID,
  CUSTOM_APP_ICON_MAX_BYTES,
  CUSTOM_APP_ICON_MAX_SIDE,
  CUSTOM_APP_ICON_MIN_SIDE,
  DEFAULT_APP_ICON_ID,
  normalizeAppIconId,
  type AppIconId,
  type CustomAppIconImportFailureCode
} from '../../../../../shared/app-lifecycle/identity/app-icon'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useTranslate, type Translate } from '@/i18n/use-translate'

const BUILT_IN_APP_ICON_IDS: readonly AppIconId[] = APP_ICON_OPTIONS.map((option) => option.id)

export type AppIconChoice = {
  options: readonly AppIconId[]
  selected: AppIconId
  select: (icon: AppIconId) => void
  customPreviewUrl: string | null
  importCustom: () => Promise<void>
  removeCustom: () => Promise<void>
}

function importFailureText(t: Translate, code: CustomAppIconImportFailureCode): string {
  switch (code) {
    case 'unsupportedFormat':
      return t(
        'settings.appearance.appIcon.importErrors.unsupportedFormat',
        'Unsupported image. Pick a PNG or JPEG file.'
      )
    case 'unreadable':
      return t(
        'settings.appearance.appIcon.importErrors.unreadable',
        'Could not read the selected file.'
      )
    case 'tooLarge':
      return t(
        'settings.appearance.appIcon.importErrors.tooLarge',
        'Image is larger than {{max}} MB.',
        { max: CUSTOM_APP_ICON_MAX_BYTES / (1024 * 1024) }
      )
    case 'notSquare':
      return t('settings.appearance.appIcon.importErrors.notSquare', 'App icons must be square.')
    case 'tooSmall':
      return t(
        'settings.appearance.appIcon.importErrors.tooSmall',
        'Image must be at least {{min}}×{{min}} pixels.',
        { min: CUSTOM_APP_ICON_MIN_SIDE }
      )
    case 'tooBig':
      return t(
        'settings.appearance.appIcon.importErrors.tooBig',
        'Image must be at most {{max}}×{{max}} pixels.',
        { max: CUSTOM_APP_ICON_MAX_SIDE }
      )
    case 'undecodable':
      return t(
        'settings.appearance.appIcon.importErrors.undecodable',
        'Could not decode the selected image.'
      )
    case 'saveFailed':
      return t(
        'settings.appearance.appIcon.importErrors.saveFailed',
        'Could not save the custom icon.'
      )
  }
}

/** The picker row and the custom icon row under Advanced share one choice. */
export function useAppIconChoice(
  value: unknown,
  onChange: (value: AppIconId) => void
): AppIconChoice {
  const t = useTranslate()
  const [customPreviewUrl, setCustomPreviewUrl] = useState<string | null>(null)

  useEffect(() => {
    if (isWebClientLocation()) {
      return
    }
    let cancelled = false
    void window.api.appIcon
      .readCustomPreview()
      .then((url) => {
        if (!cancelled) {
          setCustomPreviewUrl(url)
        }
      })
      .catch((error: unknown) => console.warn('[app-icon] failed to read custom icon:', error))
    return () => {
      cancelled = true
    }
  }, [])

  const normalized = normalizeAppIconId(value)
  // Main falls back to Classic when the imported file is gone, so the preview does too.
  const selected =
    normalized === CUSTOM_APP_ICON_ID && customPreviewUrl === null
      ? DEFAULT_APP_ICON_ID
      : normalized

  return {
    options: customPreviewUrl
      ? [...BUILT_IN_APP_ICON_IDS, CUSTOM_APP_ICON_ID]
      : BUILT_IN_APP_ICON_IDS,
    selected,
    select: onChange,
    customPreviewUrl,
    importCustom: async () => {
      try {
        const result = await window.api.appIcon.importCustom()
        if (!result) {
          return
        }
        if (!result.ok) {
          toast.error(importFailureText(t, result.code))
          return
        }
        setCustomPreviewUrl(result.previewDataUrl)
        onChange(CUSTOM_APP_ICON_ID)
      } catch (error) {
        console.warn('[app-icon] custom icon import failed:', error)
        toast.error(importFailureText(t, 'saveFailed'))
      }
    },
    removeCustom: async () => {
      if (selected === CUSTOM_APP_ICON_ID) {
        onChange(DEFAULT_APP_ICON_ID)
      }
      setCustomPreviewUrl(null)
      await window.api.appIcon
        .removeCustom()
        .catch((error: unknown) => console.warn('[app-icon] failed to remove custom icon:', error))
    }
  }
}
