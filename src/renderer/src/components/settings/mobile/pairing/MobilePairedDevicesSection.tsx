import { Trash2 } from 'lucide-react'
import { Button } from '../../../ui/button'
import { useIntlLocale, useTranslate } from '@/i18n/use-translate'
import type { PairedMobileDevice } from '../../../mobile/paired-mobile-devices'
import { SettingsRow } from '../../form-controls/SettingsFormControls'
import { SettingsGroupNestedRows } from '../../section-layout/SettingsGroup'
import { LegacyEncryptionNotice } from '../../legacy-encryption-notice'

type MobilePairedDevicesSectionProps = {
  devices: readonly PairedMobileDevice[]
  hasQrCode: boolean
  onRevokeDevice: (deviceId: string) => void
}

export function MobilePairedDevicesSection({
  devices,
  hasQrCode,
  onRevokeDevice
}: MobilePairedDevicesSectionProps): React.JSX.Element {
  const t = useTranslate()
  const intlLocale = useIntlLocale()
  return (
    <>
      <SettingsRow
        label={t('auto.components.settings.MobilePane.5f539ff331', 'Paired devices')}
        description={
          devices.length > 0
            ? t(
                'auto.components.settings.MobilePane.3939fd062c',
                'Revoking a device disconnects it immediately.'
              )
            : undefined
        }
        control={
          devices.length > 0 ? null : (
            <span className="text-settings-detail text-muted-foreground">
              {hasQrCode
                ? t(
                    'auto.components.settings.MobilePane.1592afcc7a',
                    'No devices paired yet. Scan the QR code with the Karas mobile app.'
                  )
                : t('auto.components.settings.MobilePane.1b1b70279a', 'No devices paired yet.')}
            </span>
          )
        }
      />
      {devices.length > 0 ? (
        <SettingsGroupNestedRows>
          {devices.map((device) => (
            <div key={device.deviceId} className="flex items-center justify-between gap-4 py-2">
              <div>
                <div className="text-sm">{device.name}</div>
                <div className="text-muted-foreground text-xs">
                  {t('auto.components.settings.MobilePane.254a6d09e4', 'Paired')}{' '}
                  {new Date(device.pairedAt).toLocaleDateString(intlLocale)}
                  {device.keyFingerprint ? (
                    <span className="ml-2 font-mono text-[11px]">{device.keyFingerprint}</span>
                  ) : null}
                </div>
                {device.usesLegacyEncryption ? (
                  <LegacyEncryptionNotice
                    message={t(
                      'auto.components.settings.MobilePane.legacyEncryption',
                      'Uses older encryption. Update the Karas app on this device.'
                    )}
                  />
                ) : device.olderPairingMethod ? (
                  <div className="text-muted-foreground text-xs">
                    {t(
                      'auto.components.settings.MobilePane.olderPairingMethod',
                      'Uses an older pairing method. Update the Karas app on this phone.'
                    )}
                  </div>
                ) : null}
              </div>
              <Button
                variant="ghost-destructive"
                size="icon-sm"
                onClick={() => onRevokeDevice(device.deviceId)}
                aria-label={t('auto.components.mobile.MobileHero.34f878d04f', 'Revoke {{value0}}', {
                  value0: device.name
                })}
              >
                <Trash2 className="size-3.5" />
              </Button>
            </div>
          ))}
        </SettingsGroupNestedRows>
      ) : null}
    </>
  )
}
