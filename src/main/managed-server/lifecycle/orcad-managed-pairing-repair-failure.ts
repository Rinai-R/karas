export const KARASD_PAIRING_REPAIR_FAILED_CODE = 'karasd_pairing_repair_failed'

export class OrcadManagedPairingRepairFailedError extends Error {
  readonly code = KARASD_PAIRING_REPAIR_FAILED_CODE
  constructor(reason: string) {
    super(
      `${KARASD_PAIRING_REPAIR_FAILED_CODE}: the Karas server on this host no longer accepts this ` +
        `computer, and Karas couldn't pair with it again over SSH: ${reason}. Nothing on the host ` +
        `was stopped; its terminals can't be verified until Karas pairs again. Connect again to retry.`
    )
    this.name = 'OrcadManagedPairingRepairFailedError'
  }
}
