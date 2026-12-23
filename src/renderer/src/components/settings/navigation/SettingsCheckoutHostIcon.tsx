import { Laptop, Server, Terminal } from 'lucide-react'
import type { ProjectHostSetup } from '../../../../../shared/project/project-types'
import { parseExecutionHostId } from '../../../../../shared/execution-host/execution-host'
import type { GitHubRepositoryIdentity } from '../../../../../shared/github/repositories/repository-identity'
import type { RepoIcon } from '../../../../../shared/repository/appearance/repo-icon'
import type { Translate } from '@/i18n/use-translate'
import {
  selectExecutionHostDisplayLabel,
  type ExecutionHostLabelState
} from '@/runtime/hosts/display/execution-host-display-label'
import type { SettingsProject } from './settings-project-list'
import { getSettingsCheckoutHostId } from './settings-checkout-list'

export function SettingsCheckoutHostIcon({
  setup
}: {
  setup: ProjectHostSetup
}): React.JSX.Element {
  const kind = parseExecutionHostId(getSettingsCheckoutHostId(setup))?.kind
  const Icon = kind === 'local' ? Laptop : kind === 'ssh' ? Terminal : Server
  return <Icon className="size-4 shrink-0" aria-hidden />
}

export function selectSettingsCheckoutHostLabel(
  state: ExecutionHostLabelState,
  setup: ProjectHostSetup,
  t: Translate
): string {
  const hostId = getSettingsCheckoutHostId(setup)
  const label = selectExecutionHostDisplayLabel(state, hostId, {
    sshEnvironmentId: setup.runtimeOwnerEnvironmentId,
    t
  })
  return parseExecutionHostId(hostId)?.kind === 'ssh' && hostId !== setup.hostId
    ? t('auto.components.settings.RepositoryPane.nestedHostLabel', '{{value0}} via {{value1}}', {
        value0: label,
        value1: selectExecutionHostDisplayLabel(state, setup.hostId, { t })
      })
    : label
}

export type SettingsProjectNavSection = {
  id: string
  title: string
  project?: SettingsProject
  activeCheckout?: ProjectHostSetup
  badgeColor?: string
  repoIcon?: RepoIcon | null
  upstream?: GitHubRepositoryIdentity | null
}
