import React from 'react'
import { Search, X } from 'lucide-react'
import { isClipboardTextByteLengthOverLimit } from '../../../../../shared/clipboard/clipboard-text'
import { formatKeybindingList } from '../../../../../shared/keybindings/formatting'
import type { KeybindingDefinition } from '../../../../../shared/keybindings/types'
import { Button } from '../../ui/button'
import { Input } from '../../ui/input'
import { SettingsSegmentedControl } from '../form-controls/SettingsFormControls'
import { getCommonShortcutLabel } from './common-shortcuts'
import type { ShortcutTerminalStatus } from './shortcut-terminal-status'
import { matchesSettingsSearch, type SettingsSearchEntry } from '../search/settings-search'
import { translate } from '@/i18n/i18n'
import { useTranslate } from '@/i18n/use-translate'

export type ShortcutFilter = 'all' | 'modified' | 'unassigned' | 'conflicts'

export type ShortcutRowModel = {
  item: KeybindingDefinition
  groupTitle: string
  effective: readonly string[]
  modified: boolean
  clearOnly: boolean
  warnings: readonly string[]
  terminalStatus?: ShortcutTerminalStatus
}

export type ShortcutRowsByGroup = {
  title: string
  rows: ShortcutRowModel[]
}

const SHORTCUT_FILTER_LABELS: Record<ShortcutFilter, () => string> = {
  all: () => translate('auto.components.settings.ShortcutFilterRail.filterAll', 'All'),
  modified: () => translate('auto.components.settings.ShortcutCommandBlock.287e07ddde', 'Modified'),
  unassigned: () =>
    translate('auto.components.settings.ShortcutFilterRail.filterUnassigned', 'Unassigned'),
  conflicts: () =>
    translate('auto.components.settings.ShortcutFilterRail.filterConflicts', 'Conflicts')
}

export const SHORTCUT_LOCAL_SEARCH_QUERY_MAX_BYTES = 2 * 1024

export function isShortcutLocalSearchQueryTooLarge(
  query: string,
  maxBytes = SHORTCUT_LOCAL_SEARCH_QUERY_MAX_BYTES
): boolean {
  return isClipboardTextByteLengthOverLimit(query, maxBytes)
}

export function normalizeShortcutLocalSearchQuery(query: string): string | null {
  if (isShortcutLocalSearchQueryTooLarge(query)) {
    return null
  }
  return query.trim().toLowerCase()
}

export function getShortcutSearchEntry(row: ShortcutRowModel): SettingsSearchEntry {
  const commonLabel = getCommonShortcutLabel(row.item.id)
  return {
    title: row.item.title,
    description: translate(
      'auto.components.settings.ShortcutFilterRail.1d5634ba31',
      '{{value0}} shortcut',
      { value0: row.groupTitle }
    ),
    keywords: [...row.item.searchKeywords, ...(commonLabel ? [commonLabel] : [])]
  }
}

// Title-only sidebar queries can select the pane without matching rows; keep all rows rather than blanking it.
export function buildShortcutGlobalSearchMatcher(
  rows: readonly ShortcutRowModel[],
  searchQuery: string
): (row: ShortcutRowModel) => boolean {
  const rowMatches = (row: ShortcutRowModel): boolean =>
    matchesSettingsSearch(searchQuery, getShortcutSearchEntry(row))
  return rows.some(rowMatches) ? rowMatches : () => true
}

export function matchesShortcutFilter(row: ShortcutRowModel, filter: ShortcutFilter): boolean {
  switch (filter) {
    case 'modified':
      return row.modified
    case 'unassigned':
      return row.effective.length === 0
    case 'conflicts':
      return row.warnings.length > 0
    case 'all':
      return true
  }
}

export function matchesShortcutLocalSearch(
  row: ShortcutRowModel,
  query: string,
  platform: NodeJS.Platform
): boolean {
  if (!query) {
    return true
  }
  if (isShortcutLocalSearchQueryTooLarge(query)) {
    return false
  }
  const searchableText = [
    row.item.title,
    row.item.id,
    row.groupTitle,
    ...row.item.searchKeywords,
    formatKeybindingList(row.effective, platform)
  ]
  return searchableText.some((value) => value.toLowerCase().includes(query))
}

export function ShortcutFilterRail({
  searchInputRef,
  query,
  onQueryChange,
  filter,
  onFilterChange,
  filterCounts,
  visibleCount,
  totalCount
}: {
  searchInputRef: React.Ref<HTMLInputElement>
  query: string
  onQueryChange: (value: string) => void
  filter: ShortcutFilter
  onFilterChange: (value: ShortcutFilter) => void
  filterCounts: Record<ShortcutFilter, number>
  visibleCount: number
  totalCount: number
}): React.JSX.Element {
  const t = useTranslate()

  return (
    <div data-settings-row="" className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
      <div className="flex min-w-0 grow basis-56 items-center gap-3">
        <div className="relative min-w-0 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            ref={searchInputRef}
            aria-label={t(
              'auto.components.settings.ShortcutFilterRail.02dc7d4251',
              'Find shortcuts'
            )}
            value={query}
            onChange={(event) => onQueryChange(event.target.value)}
            placeholder={t(
              'auto.components.settings.ShortcutFilterRail.f733c4b89f',
              'Search command or keys'
            )}
            className="h-8 pl-8 pr-8 text-sm"
          />
          {query ? (
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={t(
                'auto.components.settings.ShortcutFilterRail.df8466f3fc',
                'Clear shortcut search'
              )}
              onClick={() => onQueryChange('')}
              className="absolute top-1/2 right-1 -translate-y-1/2 text-muted-foreground"
            >
              <X className="size-3" />
            </Button>
          ) : null}
        </div>
        <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
          {visibleCount}/{totalCount}
        </span>
      </div>
      <SettingsSegmentedControl
        size="sm"
        value={filter}
        onChange={onFilterChange}
        ariaLabel={t(
          'auto.components.settings.ShortcutFilterRail.8a1e78c14b',
          'Shortcut status filters'
        )}
        options={(Object.keys(SHORTCUT_FILTER_LABELS) as ShortcutFilter[]).map((id) => ({
          value: id,
          label: (
            <>
              {SHORTCUT_FILTER_LABELS[id]()}{' '}
              <span className="tabular-nums opacity-80">{filterCounts[id]}</span>
            </>
          )
        }))}
      />
    </div>
  )
}
