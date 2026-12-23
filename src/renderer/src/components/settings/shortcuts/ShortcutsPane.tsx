import { shallow } from '@/store/shallow'
import { useAppStoreWithHostStatuses } from '@/store/slices/runtime-status/views/use-runtime-status-view'
import React, { useMemo, useRef, useState } from 'react'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import { KeybindingsFileActions } from './KeybindingsFileActions'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { getShortcutSearchEntry, ShortcutFilterRail } from './ShortcutFilterRail'
import type { ShortcutFilter, ShortcutRowModel } from './ShortcutFilterRail'
import { ShortcutRows, ShortcutRowsList, type ShortcutRowsEditor } from './ShortcutRowsList'
import { ShortcutTerminalPolicyControl } from './ShortcutTerminalPolicyControl'
import { getTerminalShortcutPolicySearchEntry } from './shortcuts-search'
import { matchesSettingsSearch, normalizeSettingsSearchQuery } from '../search/settings-search'
import { adjustRecordingIndexAfterRemove, removeBindingAt } from './shortcut-binding-list-mutations'
import { useTranslate } from '@/i18n/use-translate'
import { getClientCreationActionPolicy } from '@/lib/workspace/creation/surface-policy/client-creation-action-policy'
import { buildShortcutRowVisibility } from './shortcut-row-visibility'
import { KeybindingFileDiagnostics } from './KeybindingFileDiagnostics'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import { SettingsGroupDisclosure } from '../section-layout/SettingsGroupDisclosure'
import { COMMON_SHORTCUT_GROUPS, getCommonShortcutLabel } from './common-shortcuts'
import { useKeybindingActionEditor } from './use-keybinding-action-editor'
import { useShortcutRecorderFocus } from './use-shortcut-recorder-focus'
import type {
  KeybindingActionId,
  KeybindingInput,
  KeybindingOverrides
} from '../../../../../shared/keybindings/types'
import { appStoreActions } from '@/store/actions'

const EMPTY_COMMON_OVERRIDES: KeybindingOverrides = {}
const COMMON_ACTION_IDS: ReadonlySet<KeybindingActionId> = new Set(
  COMMON_SHORTCUT_GROUPS.flatMap((group) => group.actionIds)
)

/** A common action has a row in both lists, so a recording names the list it was started from. */
type ShortcutListId = 'common' | 'all'

type ShortcutRecording = {
  list: ShortcutListId
  actionId: KeybindingActionId
  bindingIndex: number
}

export function ShortcutsPane(): React.JSX.Element {
  const t = useTranslate()
  const searchQuery = useAppStoreKey('settingsSearchQuery')
  const terminalShortcutPolicy = useAppStoreKey(
    'settings',
    (settings) => settings?.terminalShortcutPolicy ?? 'karas-first'
  )
  const updateSettings = appStoreActions.updateSettings
  const disableKeybindingAction = appStoreActions.disableKeybindingAction
  const {
    platform,
    catalog,
    keybindings,
    keybindingSnapshot,
    errors,
    setErrors,
    clearError,
    mountedRef,
    effectiveBindingsForAction,
    saveBindings,
    captureBinding: captureBindingAt
  } = useKeybindingActionEditor()
  const [managedBrowserCreationEnabled, mobileEmulatorCreationEnabled] =
    useAppStoreWithHostStatuses((state, statuses) => {
      const policy = getClientCreationActionPolicy(state, state.activeWorktreeId, statuses)
      return [
        policy['managed-browser'].state === 'enabled',
        policy['mobile-emulator'].state === 'enabled'
      ] as const
    }, shallow)
  const agentDashboardEnabled = useAppStoreKey(
    'settings',
    (settings) => settings?.experimentalAgentDashboardPopout === true
  )
  const [recording, setRecording] = useState<ShortcutRecording | null>(null)
  const [disableMemory, setDisableMemory] = useState<Partial<Record<KeybindingActionId, string[]>>>(
    {}
  )
  const [shortcutQuery, setShortcutQuery] = useState('')
  const [shortcutFilter, setShortcutFilter] = useState<ShortcutFilter>('all')
  const [seenSearchQuery, setSeenSearchQuery] = useState(searchQuery)
  const shortcutSearchRef = useRef<HTMLInputElement>(null)
  const searching = normalizeSettingsSearchQuery(searchQuery) !== ''

  // A settings search must reach every row, so it drops the list's own filters.
  if (searchQuery !== seenSearchQuery) {
    setSeenSearchQuery(searchQuery)
    if (searching) {
      setShortcutQuery('')
      setShortcutFilter('all')
    }
  }
  if (!agentDashboardEnabled && recording?.actionId === 'dashboard.toggle') {
    setRecording(null)
  }
  useShortcutRecorderFocus(recording !== null)

  const { groups, conflictByAction } = catalog
  const commonOverrides = keybindingSnapshot?.commonOverrides ?? EMPTY_COMMON_OVERRIDES
  const { filterCounts, shortcutRows, visibleShortcutCount, visibleShortcutGroups } = useMemo(
    () =>
      buildShortcutRowVisibility(
        {
          groups,
          keybindings,
          commonOverrides,
          conflictByAction,
          terminalShortcutPolicy,
          platform,
          managedBrowserCreationEnabled,
          mobileEmulatorCreationEnabled,
          agentDashboardEnabled,
          settingsSearchQuery: searchQuery,
          shortcutQuery,
          shortcutFilter
        },
        t
      ),
    [
      agentDashboardEnabled,
      commonOverrides,
      conflictByAction,
      groups,
      keybindings,
      managedBrowserCreationEnabled,
      mobileEmulatorCreationEnabled,
      platform,
      searchQuery,
      shortcutFilter,
      shortcutQuery,
      t,
      terminalShortcutPolicy
    ]
  )

  const removeBinding = async (actionId: KeybindingActionId, index: number): Promise<void> => {
    setErrors((prev) => ({ ...prev, [actionId]: undefined }))
    const current = effectiveBindingsForAction(actionId)
    await saveBindings(actionId, removeBindingAt(current, index))
  }

  const resetBinding = async (
    actionId: KeybindingActionId,
    button: HTMLButtonElement
  ): Promise<void> => {
    const restoreFocus =
      !agentDashboardEnabled && actionId === 'dashboard.toggle' && document.activeElement === button
    if (
      (await saveBindings(actionId, effectiveBindingsForAction(actionId, {}))) &&
      restoreFocus &&
      (document.activeElement === button || document.activeElement === document.body)
    ) {
      shortcutSearchRef.current?.focus({ preventScroll: true })
    }
  }

  const disableBinding = async (actionId: KeybindingActionId): Promise<void> => {
    setErrors((prev) => ({ ...prev, [actionId]: undefined }))
    try {
      await disableKeybindingAction(actionId)
    } catch (error) {
      if (mountedRef.current) {
        setErrors((prev) => ({
          ...prev,
          [actionId]:
            error instanceof Error
              ? error.message
              : t(
                  'auto.components.settings.ShortcutsPane.errors.disableFailed',
                  'Failed to disable shortcut.'
                )
        }))
      }
    }
  }

  const clearRecordingForAction = (actionId: KeybindingActionId): void =>
    setRecording((current) => (current?.actionId === actionId ? null : current))

  const startRecording = (
    list: ShortcutListId,
    actionId: KeybindingActionId,
    bindingIndex: number
  ): void => {
    setRecording({ list, actionId, bindingIndex })
    // Click-away keeps a row's error; drop every stale one once any new recording starts.
    setErrors({})
  }

  const captureBinding = async (
    actionId: KeybindingActionId,
    input: KeybindingInput
  ): Promise<void> => {
    if (await captureBindingAt(actionId, input, recording?.bindingIndex ?? null)) {
      setRecording(null)
    }
  }

  const editorFor = (list: ShortcutListId): ShortcutRowsEditor => ({
    platform,
    errors,
    disableMemory,
    recordingActionId: recording?.list === list ? recording.actionId : null,
    recordingBindingIndex: recording?.list === list ? recording.bindingIndex : null,
    onStartRecordingAt: (actionId, index) => startRecording(list, actionId, index),
    onAppendBinding: (actionId) =>
      startRecording(list, actionId, effectiveBindingsForAction(actionId).length),
    onCancelRecording: () => setRecording(null),
    onCapture: (actionId, input) => void captureBinding(actionId, input),
    onClearError: clearError,
    onRemoveBindingAt: (actionId, index) => {
      // Adjust pending capture after removal shifts slots, or clear it if its row was removed.
      if (recording?.actionId === actionId) {
        const bindingIndex = adjustRecordingIndexAfterRemove(recording.bindingIndex, index)
        setRecording(bindingIndex === null ? null : { ...recording, bindingIndex })
      }
      void removeBinding(actionId, index)
    },
    onResetAction: (actionId, button) => {
      clearRecordingForAction(actionId)
      void resetBinding(actionId, button)
    },
    onDisableAction: (actionId) => {
      const current = effectiveBindingsForAction(actionId)
      setDisableMemory((memory) => ({ ...memory, [actionId]: current }))
      clearRecordingForAction(actionId)
      void disableBinding(actionId)
    },
    onEnableAction: (actionId) => {
      const remembered = disableMemory[actionId]
      if (remembered && remembered.length > 0) {
        void saveBindings(actionId, remembered)
      }
    }
  })

  const policyEntry = getTerminalShortcutPolicySearchEntry()
  const policyMatches = matchesSettingsSearch(searchQuery, policyEntry)
  const matchedRows = searching
    ? shortcutRows.filter((row) => matchesSettingsSearch(searchQuery, getShortcutSearchEntry(row)))
    : shortcutRows
  // A query that only names the page matches no row; keep the page as it is then.
  const commonRowPool = matchedRows.length > 0 || policyMatches ? matchedRows : shortcutRows
  const forceOpenAll =
    searching && (policyMatches || matchedRows.some((row) => !COMMON_ACTION_IDS.has(row.item.id)))

  return (
    <>
      <KeybindingFileDiagnostics diagnostics={keybindingSnapshot?.diagnostics ?? []} />

      {COMMON_SHORTCUT_GROUPS.map((group) => {
        const rows = group.actionIds
          .map((actionId) => commonRowPool.find((row) => row.item.id === actionId))
          .filter((row): row is ShortcutRowModel => row !== undefined)
        return rows.length > 0 ? (
          <SettingsGroup key={group.id} title={group.title()}>
            <ShortcutRows rows={rows} labelFor={getCommonShortcutLabel} {...editorFor('common')} />
          </SettingsGroup>
        ) : null
      })}

      <SettingsGroup>
        <SettingsGroupDisclosure
          label={t('settings.pages.shortcuts.all', 'All shortcuts')}
          forceOpen={forceOpenAll}
          flush
        >
          {policyMatches ? (
            <ShortcutTerminalPolicyControl
              terminalShortcutPolicy={terminalShortcutPolicy}
              keywords={policyEntry.keywords}
              updateSettings={updateSettings}
            />
          ) : null}
          <SettingsRow
            label={t('settings.pages.shortcuts.file', 'Keybindings file')}
            description={
              <span className="break-all font-mono text-xs">
                {keybindingSnapshot?.path ??
                  t(
                    'auto.components.settings.ShortcutsPane.d8c988dab4',
                    '~/.karas/keybindings.json'
                  )}
              </span>
            }
            control={<KeybindingsFileActions />}
          />
          <ShortcutFilterRail
            searchInputRef={shortcutSearchRef}
            query={shortcutQuery}
            onQueryChange={setShortcutQuery}
            filter={shortcutFilter}
            onFilterChange={setShortcutFilter}
            filterCounts={filterCounts}
            visibleCount={visibleShortcutCount}
            totalCount={shortcutRows.length}
          />
          <ShortcutRowsList groups={visibleShortcutGroups} {...editorFor('all')} />
        </SettingsGroupDisclosure>
      </SettingsGroup>
    </>
  )
}
