import type { TelemetryConsentState } from '../../../../../shared/telemetry/telemetry-consent-types'
import { SettingsRow } from '../form-controls/SettingsFormControls'
import { PrivacyDiagnosticsSection } from './PrivacyDiagnosticsSection'
import { PRIVACY_SETTING_ANCHORS } from './privacy-search'
import { useTranslate } from '@/i18n/use-translate'

export type EnvBlockedReason = 'do_not_track' | 'karas_disabled' | 'ci'
export type BlockedReason = { kind: 'env'; reason: EnvBlockedReason }

export function isEnvBlocked(consent: TelemetryConsentState | null): consent is {
  effective: 'disabled'
  reason: EnvBlockedReason
} {
  return (
    consent?.effective === 'disabled' &&
    (consent.reason === 'do_not_track' ||
      consent.reason === 'karas_disabled' ||
      consent.reason === 'ci')
  )
}

export function envVarNameForReason(reason: EnvBlockedReason): string {
  if (reason === 'do_not_track') {
    return 'DO_NOT_TRACK'
  }
  if (reason === 'karas_disabled') {
    return 'KARAS_TELEMETRY_DISABLED'
  }
  return 'CI'
}

export function computeBlockedReason(consent: TelemetryConsentState | null): BlockedReason | null {
  if (isEnvBlocked(consent)) {
    return { kind: 'env', reason: consent.reason }
  }
  return null
}

export function PrivacyPane(): React.JSX.Element {
  const t = useTranslate()

  return (
    <div id={PRIVACY_SETTING_ANCHORS.overview}>
      <div id={PRIVACY_SETTING_ANCHORS.usageData}>
        <SettingsRow
          label={t('auto.components.settings.PrivacyPane.localOnlyTitle', 'Telemetry disabled')}
          description={t(
            'auto.components.settings.PrivacyPane.localOnlyDescription',
            'Usage telemetry, Karas Cloud sign-in, and remote crash/feedback uploads are permanently disabled in this local-first build.'
          )}
          control={null}
        />
      </div>
      <PrivacyDiagnosticsSection />
    </div>
  )
}
