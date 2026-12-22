import type { JiraProject } from '../../../../../shared/jira/jira-types'

export function getJiraProjectSelectionKey(project: JiraProject): string {
  return `${project.siteId ?? 'selected'}:${project.id}`
}
