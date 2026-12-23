import { useState } from 'react'
import type { BotAgent, BotSurface } from '../../../src/shared/bot-types'
import { proposalCreateParams, type BotProposal } from '../../../src/shared/bots/bot-proposal'
import { botTemplateWord } from '../../../src/shared/bots/bot-template-text'
import { botTemplate } from '../../../src/shared/bots/bot-templates'
import type { BotCreateParams } from '../../../src/shared/rpc-contract/bots-params'
import type { Translate } from '../i18n/mobile-i18n'
import { useMobileTranslation } from '../i18n/use-mobile-translation'
import { triggerError, triggerSuccess } from '../platform/haptics/haptics'
import type { RpcClient } from '../transport/rpc/rpc-client-contract'
import { botCreate } from './bot-sheet-operations'
import type { PhoneBot } from './host-bots-operations'
import type { BotImportFrom } from './MobileBotImportSheet'
import { isOlderHostPurposeRefusal, type NewBotSeed } from './MobileNewBotPickers'
import type { NewBotComputer } from './new-bot-computers'

type ImportedBot = { name: string; importFrom: BotImportFrom }
type NewBotDraft = {
  name: string
  purpose: string
  avatar: string
  agent: BotAgent
  surface: BotSurface | undefined
  proposal?: BotProposal
  seed?: NewBotSeed
}

export function newBotCreateParams(
  draft: NewBotDraft,
  templatePackages: boolean,
  imported: ImportedBot | undefined,
  t: Translate
): BotCreateParams {
  const { agent, avatar, surface, name, seed } = draft
  const choice = { agent, avatar, ...(surface ? { surface } : {}) }
  if (imported) {
    return { ...imported, ...choice }
  }
  const made = draft.proposal ?? { name, purpose: draft.purpose.trim() }
  const template = botTemplate(draft.proposal?.templateId)
  // A workspace without a purpose makes a plain bot, including when handed over.
  return {
    ...(made.purpose.trim()
      ? proposalCreateParams({ ...made, name, surface }, agent, {
          templatePackages,
          templateNameShown: template ? botTemplateWord(template, 'name', t) : undefined,
          ...(seed?.fromOffer ? { fromOffer: seed.fromOffer } : {})
        })
      : { name }),
    ...choice,
    ...(seed?.takingOver ? { takingOver: true } : {})
  }
}

export function useCreateMobileBot() {
  const t = useMobileTranslation()
  const [creating, setCreating] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [purposeRefusedBy, setPurposeRefusedBy] = useState<string | null>(null)
  const submit = async (
    client: RpcClient,
    computer: NewBotComputer,
    draft: NewBotDraft,
    imported?: ImportedBot
  ): Promise<PhoneBot | null> => {
    setCreating(true)
    setError(null)
    setPurposeRefusedBy(null)
    try {
      const request = newBotCreateParams(draft, computer.templatePackages === true, imported, t)
      const { bot } = botCreate.interpret(await botCreate.request(client, request))
      triggerSuccess()
      return bot
    } catch (error) {
      triggerError()
      if (isOlderHostPurposeRefusal(error, draft.proposal?.purpose ?? draft.purpose.trim())) {
        setPurposeRefusedBy(computer.id)
      } else {
        setError(
          error instanceof Error ? error.message : t('bots.new.failed', 'Couldn’t create the bot')
        )
      }
      return null
    } finally {
      setCreating(false)
    }
  }
  return { creating, error, setError, purposeRefusedBy, submit }
}
