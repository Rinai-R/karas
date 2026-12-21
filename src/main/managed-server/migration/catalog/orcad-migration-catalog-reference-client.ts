import { parseOrcadMigrationCatalogReferenceAbortResult } from '../../../../shared/orcad-migration/orcad-migration-catalog-state'
import type {
  OrcadMigrationCatalogReference,
  OrcadMigrationCatalogReferenceAbortResult
} from '../../../../shared/orcad-migration/orcad-migration-manifest'
import { KARASD_MIGRATION_CATALOG_ABORT_BY_REFERENCE_RUNTIME_CAPABILITY } from '../../../../shared/remote-runtime/protocol/orcad-runtime-capabilities'
import { parsePairingCode } from '../../../../shared/remote-runtime/pairing/pairing'
import type { RuntimeRpcResponse } from '../../../../shared/remote-runtime/rpc/runtime-rpc-envelope'
import {
  KARASD_MIGRATION_DESTINATION_UNSUPPORTED,
  sendSupportedMigrationRequest,
  type CatalogRequestOptions
} from './orcad-migration-request'

/** Unlike migration-unsupported, this refusal cannot prove no earlier stage exists. */
export const KARASD_MIGRATION_DESTINATION_ABORT_BY_REFERENCE_UNSUPPORTED =
  'karasd_migration_destination_abort_by_reference_unsupported:Update Karas on this host to cancel this move.'

/** Abort by manifest identity when the full request cannot fit the sealed frame. */
export async function abortRemoteOrcadMigrationCatalogByReference(
  pairingCode: string,
  manifest: OrcadMigrationCatalogReference,
  options: CatalogRequestOptions = {}
): Promise<OrcadMigrationCatalogReferenceAbortResult> {
  const pairing = parsePairingCode(pairingCode)
  if (!pairing) {
    throw new Error('karasd_migration_pairing_code_invalid')
  }
  let supportsReference = false
  let response: RuntimeRpcResponse<unknown>
  try {
    response = await sendSupportedMigrationRequest(
      pairing,
      'karasd.migration.abortCatalogByReference',
      { migrationId: manifest.migrationId, manifestSha256: manifest.manifestSha256 },
      options,
      false,
      null,
      (capabilities) => {
        supportsReference = capabilities.includes(
          KARASD_MIGRATION_CATALOG_ABORT_BY_REFERENCE_RUNTIME_CAPABILITY
        )
        if (!supportsReference) {
          throw new Error(KARASD_MIGRATION_DESTINATION_ABORT_BY_REFERENCE_UNSUPPORTED)
        }
      }
    )
  } catch (error) {
    // A missing method on a host that advertised it proves nothing about what it staged.
    if (
      supportsReference &&
      error instanceof Error &&
      error.message === KARASD_MIGRATION_DESTINATION_UNSUPPORTED
    ) {
      throw new Error(KARASD_MIGRATION_DESTINATION_ABORT_BY_REFERENCE_UNSUPPORTED)
    }
    throw error
  }
  if (!response.ok) {
    throw new Error(`karasd_migration_abort_failed:${response.error.message}`)
  }
  return parseOrcadMigrationCatalogReferenceAbortResult(response.result, manifest)
}
