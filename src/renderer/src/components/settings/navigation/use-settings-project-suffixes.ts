import { useMemo } from 'react'
import { useShallow } from '@/store/shallow'
import { useTranslate } from '@/i18n/use-translate'
import { useAppStoreFields } from '@/store/use-app-store-keys'
import { getSettingsProjectNameSuffixes } from './settings-checkout-list'
import {
  selectSettingsCheckoutHostLabel,
  type SettingsProjectNavSection
} from './SettingsCheckoutHostIcon'

export function useSettingsProjectSuffixes(
  repoSections: readonly SettingsProjectNavSection[]
): ReadonlyMap<string, string> {
  const t = useTranslate()
  const sameNameProjects = useMemo(() => {
    const titleCounts = new Map<string, number>()
    for (const { title } of repoSections) {
      titleCounts.set(title, (titleCounts.get(title) ?? 0) + 1)
    }
    return repoSections.flatMap(({ id, title, project }) => {
      if ((titleCounts.get(title) ?? 0) < 2 || !project) {
        return []
      }
      const setup = project.setups.find((entry) => entry.repoId === project.representativeRepoId)
      return setup ? [{ id, title, setup }] : []
    })
  }, [repoSections])
  const sameNameHosts = useAppStoreFields(
    [
      'settings',
      'runtimeEnvironments',
      'runtimeStatusByEnvironmentId',
      'sshTargetLabels',
      'removedSshTargetLabels',
      'sshStateByEnvironment'
    ],
    useShallow((state) =>
      sameNameProjects.map(({ setup }) => selectSettingsCheckoutHostLabel(state, setup, t))
    )
  )
  return useMemo(
    () =>
      getSettingsProjectNameSuffixes(
        sameNameProjects.map((entry, index) => ({ ...entry, host: sameNameHosts[index] }))
      ),
    [sameNameHosts, sameNameProjects]
  )
}
