import { useState } from 'react'
import { Collapsible } from '../../ui/collapsible'
import { IntegrationRow } from '../../integrations/presentation/integration-card-shell'
import { Button } from '../../ui/button'
import { Switch } from '../../ui/switch'
import { appStoreActions } from '@/store/actions'
import { useAppStoreKey } from '@/store/use-app-store-keys'
import {
  TASK_PROVIDERS,
  normalizeVisibleTaskProviders,
  resolveVisibleTaskProvider,
  type TaskProvider
} from '../../../../../shared/work-items/task-providers'
import { useSettingsTargetReveal } from '../section-layout/settings-target-highlight'
import {
  AzureDevOpsIntegrationCard,
  GiteaIntegrationCard
} from '../../integrations/source-control/token-source-control-integration-cards'
import { BitbucketIntegrationCard } from '../../integrations/source-control/bitbucket-integration-card'
import {
  GitHubIntegrationCard,
  GitLabIntegrationCard
} from '../../integrations/source-control/cli-source-control-integration-cards'
import { JiraIntegrationCard } from '../../integrations/task-trackers/jira-integration-card'
import { LinearIntegrationCard } from '../../integrations/task-trackers/linear-integration-card'
import { IntegrationCardPresentationProvider } from '../../integrations/presentation/integration-card-presentation'
import { usePickedPreflightCardStatuses } from '../../integrations/source-control/source-control-preflight-card-status'
import { isWebClientLocation } from '@/app-shell/platform/web-client-location'
import { useIntegrationProviderStatusRefresh } from '../../../runtime/hosts/observations/use-integration-provider-status-refresh'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { SettingsGroup } from '../section-layout/SettingsGroup'
import {
  INTEGRATION_SETTING_TARGET_IDS,
  ISSUE_PROVIDER_NAMES,
  issueSearchTargetId
} from './integrations-search'
import { useTranslate } from '@/i18n/use-translate'
import type { SettingsHostScope } from '../host-scope/settings-host-scope'
import { SettingsHostBadge, settingsHostSentenceName } from '../host-scope/SettingsHostBadge'
import { useScopeServerName } from '../../provider-accounts/use-provider-host-scope'

function ProviderRow({
  id,
  expanded,
  setExpanded,
  extraAction,
  children
}: {
  expanded: string | null
  extraAction?: React.ReactNode
  setExpanded: (id: string | null) => void
  id: string
  children: React.ReactNode
}): React.JSX.Element {
  const reveal = useSettingsTargetReveal<HTMLDivElement>(() => setExpanded(id))
  const open = expanded === id
  return (
    <Collapsible
      ref={reveal}
      id={id}
      open={open}
      onOpenChange={(next) => setExpanded(next ? id : null)}
      className="scroll-mt-6 @container"
    >
      <IntegrationRow value={{ open, extraAction }}>{children}</IntegrationRow>
    </Collapsible>
  )
}

/** Names the picked server beside the Integrations page heading. */
export function IntegrationsHostBadge({
  hostScope
}: {
  hostScope: SettingsHostScope
}): React.JSX.Element | null {
  const t = useTranslate()
  const hostName = useScopeServerName(hostScope.target)
  if (hostScope.target.kind !== 'environment') {
    return null
  }
  return (
    <SettingsHostBadge
      hostName={hostName}
      lines={[
        t(
          'components.settings.integrations.hostBadgeShowing',
          'Showing integrations from {{value0}}.',
          { value0: settingsHostSentenceName(hostName, t) }
        ),
        // A web client has no sign-ins of its own to keep.
        ...(isWebClientLocation()
          ? []
          : [
              t(
                'components.settings.integrations.hostBadgeLocalUnchanged',
                'Sign-ins on this computer are unchanged.'
              )
            ])
      ]}
    />
  )
}

export function IntegrationsPane({
  hostScope,
  showLinearGuide
}: {
  /** The guide needs a connected Linear account. */
  showLinearGuide: boolean
  /** The host the Settings Host menu names; the cards that follow it read and change that host. */
  hostScope: SettingsHostScope
}): React.JSX.Element {
  const [expanded, setExpanded] = useState<string | null>(null)
  const t = useTranslate()
  const configured = useAppStoreKey('settings', (settings) => settings?.visibleTaskProviders)
  const preferred = useAppStoreKey('settings', (settings) => settings?.defaultTaskSource)
  const visible = normalizeVisibleTaskProviders(configured)
  const [saving, setSaving] = useState<TaskProvider | null>(null)
  const [failed, setFailed] = useState(false)
  const saveVisibility = async (provider: TaskProvider, included: boolean): Promise<void> => {
    const next = TASK_PROVIDERS.filter((key) =>
      key === provider ? included : visible.includes(key)
    )
    if (saving || !next.length) {
      return
    }
    setSaving(provider)
    setFailed(false)
    try {
      await appStoreActions.updateSettingsOrThrow({
        visibleTaskProviders: next,
        defaultTaskSource: resolveVisibleTaskProvider(preferred, next)
      })
    } catch {
      setFailed(true)
    }
    setSaving(null)
  }
  const directory = { expanded, setExpanded }
  const reviewHostScope = isWebClientLocation() ? undefined : hostScope
  const usesStorePreflight = useIntegrationProviderStatusRefresh(hostScope, reviewHostScope)
  const pickedPreflight = usePickedPreflightCardStatuses(
    usesStorePreflight ? undefined : reviewHostScope
  )
  const reviewCardProps = { hostScope: reviewHostScope, pickedPreflight }

  return (
    <IntegrationCardPresentationProvider value="setup-guide">
      <div className="space-y-7">
        <SettingsGroup
          title={t('auto.components.settings.IntegrationsPane.298c65ecac', 'Review providers')}
          description={t(
            'auto.components.settings.IntegrationsPane.1683acbac4',
            'Connect the source hosts Karas can use for pull requests, merge requests, checks, and review status.'
          )}
        >
          <ProviderRow {...directory} id={INTEGRATION_SETTING_TARGET_IDS.github}>
            <GitHubIntegrationCard {...reviewCardProps} />
          </ProviderRow>
          <ProviderRow {...directory} id={INTEGRATION_SETTING_TARGET_IDS.gitlab}>
            <GitLabIntegrationCard {...reviewCardProps} />
          </ProviderRow>
          <ProviderRow {...directory} id={INTEGRATION_SETTING_TARGET_IDS.bitbucket}>
            <BitbucketIntegrationCard {...reviewCardProps} />
          </ProviderRow>
          <ProviderRow {...directory} id={INTEGRATION_SETTING_TARGET_IDS.azuredevops}>
            <AzureDevOpsIntegrationCard {...reviewCardProps} />
          </ProviderRow>
          <ProviderRow {...directory} id={INTEGRATION_SETTING_TARGET_IDS.gitea}>
            <GiteaIntegrationCard {...reviewCardProps} />
          </ProviderRow>
        </SettingsGroup>

        <SettingsGroup
          title={t('auto.components.settings.IntegrationsPane.70e885705b', 'Issue trackers')}
          description={t(
            'auto.components.settings.IntegrationsPane.3ba07f933b',
            'Connect Linear or Jira to search issues and link them to workspaces.'
          )}
        >
          <ProviderRow
            {...directory}
            id={INTEGRATION_SETTING_TARGET_IDS.linear}
            extraAction={
              showLinearGuide ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    appStoreActions.openSettingsTarget({ pane: 'linear', repoId: null })
                  }
                >
                  {t('settings.pages.connectors.linearGuide', 'Linear guide and agent skill')}
                </Button>
              ) : null
            }
          >
            <LinearIntegrationCard hostScope={hostScope} />
          </ProviderRow>
          <ProviderRow {...directory} id={INTEGRATION_SETTING_TARGET_IDS.jira}>
            <JiraIntegrationCard hostScope={hostScope} />
          </ProviderRow>
        </SettingsGroup>

        <SettingsGroup
          title={t('settings.integrations.searchLabel', 'Issue search')}
          description={
            <>
              {t(
                'settings.integrations.searchScope',
                'Issue search applies across hosts. Keep at least one provider on. Sign-ins stay unchanged.'
              )}
              {failed ? (
                <span role="alert" className="block text-destructive">
                  {t('settings.integrations.searchFailed', 'Couldn’t save issue search settings.')}
                </span>
              ) : null}
            </>
          }
        >
          {TASK_PROVIDERS.map((provider) => {
            const included = visible.includes(provider)
            const name = ISSUE_PROVIDER_NAMES[provider]
            return (
              <SettingsRow
                key={provider}
                id={issueSearchTargetId(provider)}
                className="scroll-mt-6"
                label={name}
                control={
                  <Switch
                    aria-label={t(
                      'settings.integrations.searchProvider',
                      'Include {{provider}} in issue search',
                      { provider: name }
                    )}
                    checked={included}
                    disabled={configured === undefined}
                    aria-disabled={
                      saving !== null || (included && visible.length === 1) || undefined
                    }
                    pending={saving === provider ? 'saving' : undefined}
                    onCheckedChange={(next) => void saveVisibility(provider, next)}
                  />
                }
              />
            )
          })}
        </SettingsGroup>
      </div>
    </IntegrationCardPresentationProvider>
  )
}
