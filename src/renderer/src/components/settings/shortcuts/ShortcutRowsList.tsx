import React from 'react'
import type { KeybindingActionId, KeybindingInput } from '../../../../../shared/keybindings/types'
import { ShortcutCommandBlock } from './ShortcutCommandBlock'
import type { ShortcutRowModel, ShortcutRowsByGroup } from './ShortcutFilterRail'
import { useTranslate } from '@/i18n/use-translate'
import { SettingsGroupSubsection } from '../section-layout/SettingsGroup'
import { translateShortcutGroupTitle } from './shortcut-action-copy'

const EMPTY_BINDINGS: readonly string[] = []

export type ShortcutRowsEditor = {
  platform: NodeJS.Platform
  errors: Partial<Record<KeybindingActionId, string>>
  disableMemory: Partial<Record<KeybindingActionId, string[]>>
  recordingActionId: KeybindingActionId | null
  recordingBindingIndex: number | null
  onStartRecordingAt: (actionId: KeybindingActionId, index: number) => void
  onAppendBinding: (actionId: KeybindingActionId) => void
  onCancelRecording: () => void
  onCapture: (actionId: KeybindingActionId, input: KeybindingInput) => void
  onClearError: (actionId: KeybindingActionId) => void
  onRemoveBindingAt: (actionId: KeybindingActionId, index: number) => void
  onResetAction: (actionId: KeybindingActionId, button: HTMLButtonElement) => void
  onDisableAction: (actionId: KeybindingActionId) => void
  onEnableAction: (actionId: KeybindingActionId) => void
}

export function ShortcutRows({
  rows,
  labelFor,
  errors,
  disableMemory,
  recordingActionId,
  recordingBindingIndex,
  ...editor
}: ShortcutRowsEditor & {
  rows: readonly ShortcutRowModel[]
  /** Short names for the common list, whose rows also leave the terminal policy to the full list. */
  labelFor?: (actionId: KeybindingActionId) => string | undefined
}): React.JSX.Element {
  return (
    <>
      {rows.map((row) => (
        <ShortcutCommandBlock
          key={row.item.id}
          item={row.item}
          label={labelFor?.(row.item.id)}
          groupTitle={row.groupTitle}
          effective={row.effective}
          modified={row.modified}
          clearOnly={row.clearOnly}
          error={errors[row.item.id]}
          warnings={row.warnings}
          terminalStatus={labelFor ? undefined : row.terminalStatus}
          previousBindings={disableMemory[row.item.id] ?? EMPTY_BINDINGS}
          recordingBindingIndex={recordingActionId === row.item.id ? recordingBindingIndex : null}
          {...editor}
        />
      ))}
    </>
  )
}

export function ShortcutRowsList({
  groups,
  ...editor
}: ShortcutRowsEditor & { groups: readonly ShortcutRowsByGroup[] }): React.JSX.Element {
  const t = useTranslate()
  if (groups.length === 0) {
    return (
      <p className="py-8 text-center text-sm text-muted-foreground">
        {t(
          'auto.components.settings.ShortcutRowsList.4ce3cd24d9',
          'No shortcuts match those filters.'
        )}
      </p>
    )
  }

  return (
    <>
      {groups.map((group) => (
        <SettingsGroupSubsection key={group.title} title={translateShortcutGroupTitle(group.title)}>
          <ShortcutRows rows={group.rows} {...editor} />
        </SettingsGroupSubsection>
      ))}
    </>
  )
}
