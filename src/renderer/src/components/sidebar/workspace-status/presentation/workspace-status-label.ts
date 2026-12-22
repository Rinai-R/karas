import { translate } from '@/i18n/i18n'
import type { Translate } from '@/i18n/use-translate'

/** Translate only shipped status labels; configured names remain literal. */
export function translateWorkspaceStatusLabel(
  status: { id: string; label: string },
  t: Translate = translate
): string {
  switch (status.id) {
    case 'todo':
      return !status.label.trim() || status.label === 'Todo'
        ? t('auto.components.sidebar.workspaceStatus.todo', 'Todo')
        : status.label
    case 'in-progress':
      return !status.label.trim() || status.label === 'In progress'
        ? t('auto.components.sidebar.workspaceStatus.inProgress', 'In progress')
        : status.label
    case 'in-review':
      return !status.label.trim() || status.label === 'In review'
        ? t('auto.components.sidebar.workspaceStatus.inReview', 'In review')
        : status.label
    case 'completed':
      return !status.label.trim() || status.label === 'Done'
        ? t('auto.components.sidebar.workspaceStatus.done', 'Done')
        : status.label
    default:
      return status.label
  }
}

/** Status lane headers arrive in English from the shared emitter; shipped defaults localize here. */
export function translateWorkspaceStatusHeaderLabel(
  statusId: string | null,
  label: string,
  t?: Translate
): string {
  return statusId ? translateWorkspaceStatusLabel({ id: statusId, label }, t) : label
}
