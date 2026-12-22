import { AsyncLocalStorage } from 'node:async_hooks'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, beforeEach, vi } from 'vitest'
import { installFakeAppEnvironment } from '../../../../../config/scripts/test-runtime/environment/vitest-host-ports-setup'
import { BotController } from '../../../bots/bot-controller'
import { deleteAutomationsOfBot } from '../../../bots/bot-automations-removal'
import { type botHomeFolder, localBotHomeFilesystem } from '../../../bots/bot-home'
import { Store } from '../../../persistence/loading-store/store'
import {
  closeTestStores,
  createSqliteTestStore
} from '../../../persistence/persistence-test-harness'
import type { StructuredSessionTurnOutcome } from '../../orchestration/turn-delivery/send-agent-turn'
import { OrcaRuntimeService } from '../../orca-runtime'
import { RpcDispatcher } from '../dispatcher'
import { DESKTOP_RPC_CALLER } from '../callers/rpc-caller-identity'
import type { RpcDispatchStreamingOptions } from '../dispatch/dispatcher-stream-options'
import { BOT_CREATE_METHOD } from './bots-create'
import { BOT_REMOTE_OFFER_METHODS } from './bots-remote-offers'

const { sendToChat, admitted } = vi.hoisted(() => ({
  sendToChat: vi.fn<(botId: string) => Promise<{ outcome: StructuredSessionTurnOutcome }>>(),
  admitted: {
    outcome: {
      kind: 'sent',
      clientMessageId: 'first',
      commandFingerprint: 'first',
      submission: undefined
    }
  } as const
}))
export { sendToChat, admitted }
const homes = new AsyncLocalStorage<string>()
vi.mock('../../../bots/bot-home', async (importOriginal) => {
  const original = await importOriginal<{ botHomeFolder: typeof botHomeFolder }>()
  return {
    ...original,
    botsRootFolder: () => homes.getStore(),
    botHomeFolder: (bot: Parameters<typeof botHomeFolder>[0], root?: string) =>
      original.botHomeFolder(bot, root ?? homes.getStore())
  }
})
vi.mock('../../../bots/bot-chat-session', () => ({
  runtimeBotChats: () => ({ sendToChat }),
  requireStructuredHost: async () => ({
    journalReads: async () => ({
      sendFingerprints: async () => [{ clientMessageId: 'first', fingerprint: 'first' }]
    })
  })
}))

const SOURCE_ID = 'a3726ef1-0613-47a4-831c-ce0764261a9e'
export const DESTINATION_ID = 'bc7a8696-8465-4f75-b359-2ae9906c08d1'
export const create = { name: 'Release reader', agent: 'codex' } as const
export const template = {
  ...create,
  fromTemplate: { id: 'ci-failures', skills: ['ci-failure-triage'] }
}

let root: string
beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), 'karas-paired-offer-'))
  installFakeAppEnvironment({ getPath: () => root })
  sendToChat.mockReset().mockResolvedValue(admitted)
})
afterEach(async () => {
  await closeTestStores()
  await rm(root, { recursive: true, force: true })
})

export function host(role: 'source' | 'destination', filesystem = localBotHomeFilesystem) {
  const dir = join(root, role)
  const home = join(dir, 'Bots')
  const store = createSqliteTestStore(Store, { dataFile: join(dir, 'karas-data.json') })
  const runtime = new OrcaRuntimeService(store)
  const id = role === 'source' ? SOURCE_ID : DESTINATION_ID
  vi.spyOn(runtime, 'readStoreInstallationId').mockResolvedValue(id)
  const createFolderWorkspace = vi.fn(
    async (input: Parameters<typeof store.createFolderWorkspace>[0]) =>
      store.createFolderWorkspace(input)
  )
  const bots = new BotController({
    getStore: () => store,
    notifyBotsWritten: () => {},
    createFolderWorkspace,
    deleteFolderWorkspace: async (id) => store.removeFolderWorkspace(id),
    deleteBotAutomations: (botId) =>
      deleteAutomationsOfBot(store.listAutomations(), botId, (id) => runtime.deleteAutomation(id)),
    botsRoot: () => home,
    slackIconsRoot: () => join(dir, 'bot-slack-icons'),
    filesystem
  })
  Object.assign(runtime, { bots })
  const dispatcher = new RpcDispatcher({
    runtime,
    methods: [...BOT_REMOTE_OFFER_METHODS, BOT_CREATE_METHOD]
  })
  const owner =
    role === 'source'
      ? { caller: DESKTOP_RPC_CALLER }
      : ({
          callerScope: { kind: 'runtime-paired', grants: [] },
          pairedDeviceId: 'owner-pairing'
        } as const)
  const rpc = (method: string, params: unknown, caller: RpcDispatchStreamingOptions = owner) =>
    homes.run(home, () =>
      dispatcher.dispatch({ id: method, authToken: 'fixture', method, params }, caller)
    )
  const call = async (method: string, params: unknown) => {
    const response = await rpc(method, params)
    if (!response.ok) {
      throw new Error(response.error.message)
    }
    return response.result
  }
  return { bots, store, runtime, rpc, call, home, createFolderWorkspace }
}
