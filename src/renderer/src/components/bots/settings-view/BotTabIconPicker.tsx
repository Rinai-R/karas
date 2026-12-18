import { useState } from 'react'
import {
  BOT_TAB_ICONS,
  BOT_TAB_PATHS,
  type BotTabIcon
} from '../../../../../shared/bots/bot-tab-icons'
import { useTranslate } from '@/i18n/use-translate'

type PickIcon = (icon: BotTabIcon) => Promise<unknown>

async function saveTabIcon(
  icon: BotTabIcon,
  onPick: PickIcon,
  setSaving: (saving: boolean) => void
) {
  setSaving(true)
  try {
    await onPick(icon)
  } finally {
    setSaving(false)
  }
}

export function BotTabIconPicker(props: {
  value?: BotTabIcon
  disabled: boolean
  onPick: PickIcon
}) {
  const t = useTranslate()
  const [saving, setSaving] = useState(false)
  const selected = props.value ?? 'default'
  const labels = {
    default: t('bots.settingsView.iconPeek', 'Peek'),
    idle: t('bots.settingsView.iconIdle', 'Idle'),
    cursor: t('bots.settingsView.iconCursor', 'Cursor'),
    echo: t('bots.settingsView.iconEcho', 'Echo'),
    pulse: t('bots.settingsView.iconPulse', 'Pulse'),
    glide: t('bots.settingsView.iconGlide', 'Glide'),
    pixel: t('bots.settingsView.iconPixel', 'Pixel'),
    glow: t('bots.settingsView.iconGlow', 'Glow')
  }
  return (
    <fieldset disabled={props.disabled || saving} className="@container mt-3 min-w-0">
      <legend className="mb-2 w-full px-1 text-xs text-muted-foreground">
        <span className="flex items-center justify-between gap-2">
          {t('bots.settingsView.mobileIcon', 'Mobile tab icon')}
          <span>{labels[selected]}</span>
        </span>
      </legend>
      <div className="grid grid-cols-4 gap-0.5 @[270px]:grid-cols-8">
        {BOT_TAB_ICONS.map((icon) => (
          <button
            key={icon}
            type="button"
            title={labels[icon]}
            aria-label={labels[icon]}
            aria-pressed={selected === icon}
            className="grid h-9 min-w-0 place-items-center rounded-[10px] text-foreground hover:bg-foreground/5 focus-visible:ring-2 aria-pressed:bg-foreground/[0.07] aria-pressed:inset-ring aria-pressed:inset-ring-foreground/10 dark:aria-pressed:bg-foreground/10"
            onClick={() => {
              if (icon === selected) {
                return
              }
              return saveTabIcon(icon, props.onPick, setSaving)
            }}
          >
            <svg width="24" height="24" viewBox="0 0 24 24" aria-hidden="true">
              <path fill="currentColor" fillRule="evenodd" d={BOT_TAB_PATHS[icon]} />
            </svg>
          </button>
        ))}
      </div>
    </fieldset>
  )
}
