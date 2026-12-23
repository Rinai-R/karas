import { describe, expect, it } from 'vitest'
import { setRendererUiLanguage } from '@/i18n/i18n'
import type { UiLanguage } from '../../../../shared/i18n/ui-language'
import { buildSettingsNavigationMetadata } from '@/components/settings/navigation/useSettingsNavigationMetadata'
import { getSettingsNavigationDestination } from '@/components/settings/navigation/settings-navigation-foundations'
import { isSettingsNavigationTarget } from '@/components/settings/navigation/settings-navigation-types'
import { getSettingsTargetFromSectionId } from '@/components/worktree-jump/worktree-jump-palette-settings-target'
import {
  buildCmdJSettingsResults,
  rankCmdJMiddleResults,
  type CmdJRankedMiddleResult
} from './palette-results'

describe('Cmd+J settings results', () => {
  it('opens the Remote Control page and its former settings destinations in either language', async () => {
    try {
      for (const language of ['zh', 'en'] as const) {
        await setRendererUiLanguage(language)
        const settingsResults = buildCmdJSettingsResults(
          buildSettingsNavigationMetadata({
            isMac: true,
            isWindows: false,
            isWebClient: false,
            repos: []
          })
        )
        for (const [query, id] of [
          ['Remote Control', 'settings:servers'],
          ['远程控制', 'settings:servers'],
          ['SSH', 'settings:servers:ssh'],
          ['Mobile', 'settings:servers:mobile'],
          ['手机', 'settings:servers:mobile'],
          ['Remote Karas Servers', 'settings:servers:default-runtime']
        ]) {
          const matches = rankCmdJMiddleResults({ query, settingsResults, actionResults: [] })
          const remote = matches.find(
            (row) => row.kind === 'settings' && row.sectionId === 'servers'
          )
          expect(remote?.id, query).toBe(id)
        }
      }
    } finally {
      await setRendererUiLanguage('en')
    }
  })

  it('opens the single DeepSeek provider result for its balance row wording', () => {
    const sections = buildSettingsNavigationMetadata({
      isMac: true,
      isWindows: false,
      isWebClient: false,
      repos: []
    })
    const settingsResults = buildCmdJSettingsResults(sections)
    const deepSeekId = 'settings:system:accounts-deepseek'

    expect(settingsResults.filter((result) => result.id === deepSeekId)).toHaveLength(1)
    const [top] = rankCmdJMiddleResults({
      query: 'account balance',
      settingsResults,
      actionResults: []
    })
    expect(top).toMatchObject({ id: deepSeekId, qualityClass: 'exact-intent' })
  })

  it('lists a single Han, Kana or Hangul character only where it starts a title', async () => {
    const rank = async (language: UiLanguage, query: string): Promise<CmdJRankedMiddleResult[]> => {
      await setRendererUiLanguage(language)
      const sections = buildSettingsNavigationMetadata({
        isMac: true,
        isWindows: false,
        isWebClient: false,
        repos: []
      })
      const settingsResults = buildCmdJSettingsResults(sections)
      return rankCmdJMiddleResults({ query, settingsResults, actionResults: [] })
    }
    const expectWeakTitleStartMatches = (results: CmdJRankedMiddleResult[], query: string) => {
      for (const result of results) {
        expect(result.title.startsWith(query), result.id).toBe(true)
        expect(result.qualityClass, result.id).toBe('partial-evidence')
      }
    }
    try {
      for (const [language, query] of [
        ['zh', '终'],
        ['ja', 'タ'],
        ['ko', '터']
      ] as const) {
        const results = await rank(language, query)
        expect(results.map((result) => result.id)).toContain('settings:terminal')
        expectWeakTitleStartMatches(results, query)
      }
      // 设/の sit inside every pane's keywords or titles; matching them there would list every row.
      for (const [language, query] of [
        ['zh', '设'],
        ['ja', 'の']
      ] as const) {
        expectWeakTitleStartMatches(await rank(language, query), query)
      }
      expect(await rank('en', 't')).toEqual([])
    } finally {
      await setRendererUiLanguage('en')
    }
  })

  it('produces valid navigation targets for every palette settings result and resolves system, triggers and general', () => {
    const sections = buildSettingsNavigationMetadata({
      isMac: true,
      isWindows: false,
      isWebClient: false,
      botsEnabled: true,
      repos: []
    })
    const settingsResults = buildCmdJSettingsResults(sections)
    expect(settingsResults.length).toBeGreaterThan(0)

    for (const result of settingsResults) {
      const target = getSettingsTargetFromSectionId(result.sectionId)
      if (result.targetSectionId) {
        target.sectionId = result.targetSectionId
      }
      expect(isSettingsNavigationTarget(target), result.id).toBe(true)
    }

    const resolve = (id: string) => {
      const result = settingsResults.find((entry) => entry.id === id)
      expect(result, id).toBeDefined()
      const target = getSettingsTargetFromSectionId(result!.sectionId)
      if (result!.targetSectionId) {
        target.sectionId = result!.targetSectionId
      }
      return getSettingsNavigationDestination(target, new Map(), true)
    }

    expect(resolve('settings:system')).toEqual({
      paneSectionId: 'system',
      scrollTargetId: 'system'
    })
    expect(resolve('settings:system:privacy-overview')).toEqual({
      paneSectionId: 'system',
      scrollTargetId: 'privacy-overview'
    })
    expect(resolve('settings:bots:bot-triggers')).toEqual({
      paneSectionId: 'bots',
      scrollTargetId: 'bot-triggers'
    })
    expect(resolve('settings:general')).toEqual({
      paneSectionId: 'general',
      scrollTargetId: 'general'
    })
  })
})
