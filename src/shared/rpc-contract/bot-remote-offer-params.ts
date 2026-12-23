import * as z from 'zod'
import { RuntimeHostDescriptorSchema } from '../remote-runtime/host-status/runtime-host-descriptor'
import { lazyZodSchema } from '../schema/lazy-zod-schema'
import { BOT_TUI_AGENT_ERROR, supportedBotSurface } from '../bot-types'
import { BotCreateFields } from './bots-lifecycle-params'

const InstallationId = RuntimeHostDescriptorSchema.shape.installationId

export const BotOfferKey = lazyZodSchema(() => BotCreateFields.shape.fromOffer.unwrap().strict())
export type BotOfferKey = z.infer<typeof BotOfferKey>

export const BotRemoteOfferCreateParams = lazyZodSchema(() =>
  BotCreateFields.omit({
    fromOffer: true,
    fromShare: true,
    handOff: true,
    takingOver: true,
    importFrom: true
  })
    .strict()
    .refine(supportedBotSurface, BOT_TUI_AGENT_ERROR)
)
export type BotRemoteOfferCreateParams = z.infer<typeof BotRemoteOfferCreateParams>

export const BotRemoteOfferReserve = lazyZodSchema(() =>
  z.strictObject({
    offer: BotOfferKey,
    destinationInstallationId: InstallationId,
    create: BotRemoteOfferCreateParams
  })
)

export const BotRemoteOfferReservation = lazyZodSchema(() =>
  BotRemoteOfferReserve.omit({ create: true }).extend({
    sourceInstallationId: InstallationId,
    attemptId: z.uuid(),
    digest: z.string().regex(/^[a-f0-9]{64}$/)
  })
)
export type BotRemoteOfferReservation = z.infer<typeof BotRemoteOfferReservation>

const BotRemoteOfferResult = lazyZodSchema(() =>
  z.discriminatedUnion('state', [
    z.strictObject({ state: z.literal('abandoned') }),
    z.strictObject({ state: z.enum(['created', 'deleted']), botId: z.string().min(1) })
  ])
)

export const BotRemoteOfferReceipt = lazyZodSchema(() =>
  z.strictObject({ reservation: BotRemoteOfferReservation, result: BotRemoteOfferResult })
)
export type BotRemoteOfferReceipt = z.infer<typeof BotRemoteOfferReceipt>

export const BotRemoteOfferSubmit = lazyZodSchema(() =>
  z.strictObject({ reservation: BotRemoteOfferReservation, create: BotRemoteOfferCreateParams })
)

export type BotOfferSourceState = {
  reservation: BotRemoteOfferReservation
  result?: Exclude<BotRemoteOfferReceipt['result'], { state: 'abandoned' }>
}

export type BotOfferDestinationState = {
  reservation: BotRemoteOfferReservation
} & (
  | { state: 'abandoned' }
  | { state: 'pending'; botId: string }
  | { state: 'created'; botId: string; kickoffPending?: true }
)

export type BotOfferRows = {
  botOfferSource: BotOfferSourceState
  botOfferDestination: BotOfferDestinationState
}

export function botOfferSourceKey({ botId, offerId }: BotOfferKey): string {
  return JSON.stringify([botId, offerId])
}
