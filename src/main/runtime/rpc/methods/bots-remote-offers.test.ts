import { readdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { describe, expect, it, vi } from 'vitest'
import { z } from 'zod'
import {
  admitted,
  create,
  DESTINATION_ID,
  host,
  sendToChat,
  template
} from './bots-create.test-fixture'
import { makeTestBot } from '../../../../shared/bots/bot.test-fixture'
import { BotRemoteOfferReservation } from '../../../../shared/rpc-contract/bot-remote-offer-params'
import { localBotHomeFilesystem } from '../../../bots/bot-home'
import { readPersistedState } from '../../../persistence/persistence-test-harness'
import { LOCAL_CLI_RPC_CALLER } from '../callers/rpc-caller-identity'

const sourceBot = makeTestBot()
const offer = { botId: sourceBot.id, offerId: 'offer-1' }

async function pairedHosts(filesystem?: typeof localBotHomeFilesystem) {
  const source = host('source')
  const destination = host('destination', filesystem)
  source.store.saveBot(sourceBot)
  await source.store.flushPendingOrThrowAsync()
  const reserve = async (approved: unknown = create) =>
    z.object({ reservation: BotRemoteOfferReservation }).parse(
      await source.call('bots.offer.reserve', {
        offer,
        destinationInstallationId: DESTINATION_ID,
        create: approved
      })
    ).reservation
  return { source, destination, reserve }
}

describe('paired bot offer acceptance', () => {
  it('binds the surface to the reservation and saves it on the destination', async () => {
    const { destination, reserve } = await pairedHosts()
    const approved = { ...create, agent: 'omp', surface: 'tui' }
    const reservation = await reserve(approved)
    await expect(
      destination.call('bots.offer.create', {
        reservation,
        create: { ...approved, surface: 'chat' }
      })
    ).rejects.toThrow('do not match')
    expect(destination.bots.list()).toEqual([])
    await destination.call('bots.offer.create', { reservation, create: approved })
    expect(destination.bots.list()[0]).toMatchObject({ ...approved, generation: 0 })
    expect(sendToChat).not.toHaveBeenCalled()
  })

  it('keeps the prior Home available after a remote-offer first-run checkpoint fails', async () => {
    const { bots, store } = host('destination')
    const bot = makeTestBot({
      firstRun: true,
      remoteOfferKickoff: true,
      chatSessionId: 'saved-home'
    })
    store.saveBot(bot)
    await store.flushPendingOrThrowAsync()
    vi.spyOn(store, 'flushPendingOrThrowAsync').mockRejectedValueOnce(
      new Error('checkpoint failed')
    )
    await expect(
      bots.setHome(bot.id, 'owner', { sessionId: 'unsaved-home', agent: bot.agent })
    ).rejects.toThrow('checkpoint failed')
    expect(bots.list()[0]?.chatSessionId).toBe('saved-home')
  })

  it('protects the destination workspace before its ID reaches the pending bot draft', async () => {
    const { destination, reserve } = await pairedHosts()
    const reservation = await reserve()
    destination.createFolderWorkspace.mockImplementationOnce(async (input) => {
      const workspace = destination.store.createFolderWorkspace(input)
      await expect(destination.runtime.deleteFolderWorkspace(workspace.id, {})).rejects.toThrow(
        'Cannot delete a bot home folder workspace directly.'
      )
      return workspace
    })
    await destination.call('bots.offer.create', { reservation, create })
    expect(destination.store.getFolderWorkspaces().map(({ id }) => id)).toEqual(
      destination.bots.list().map(({ folderWorkspaceId }) => folderWorkspaceId)
    )
  })

  it('survives either host restarting and a lost create reply, and settles deletion without reopening', async () => {
    const { source, destination, reserve } = await pairedHosts()
    const [reservation, duplicate] = await Promise.all([reserve(template), reserve(template)])
    expect(duplicate).toEqual(reservation)
    const savedProposer = readPersistedState(join(dirname(source.home), 'karas-data.json'))
      .bots?.[0]
    expect(savedProposer?.acceptedOffers).toEqual([
      { offerId: offer.offerId, botId: reservation.attemptId }
    ])
    await source.store.freezeWritesAsync()
    const restartedSource = host('source')
    expect(await restartedSource.call('bots.offer.reservation', offer)).toEqual({ reservation })
    await expect(
      restartedSource.call('bots.create', { ...create, fromOffer: offer })
    ).rejects.toThrow()

    const submit = { reservation, create: template }
    const persistedHome = Promise.withResolvers<string | null | undefined>()
    sendToChat.mockImplementationOnce(async (id) => {
      await destination.bots.setHome(id, 'owner', {
        sessionId: 'first-run-home',
        agent: 'claude'
      })
      const saved = readPersistedState(join(dirname(destination.home), 'karas-data.json'))
      persistedHome.resolve(saved.bots?.find((bot) => bot.id === id)?.chatSessionId)
      return admitted
    })
    const [, duplicateClick] = await Promise.all([
      destination.call('bots.offer.create', submit),
      destination.call('bots.offer.create', submit)
    ])
    const [created] = destination.bots.list()
    const receipt = { reservation, result: { state: 'created', botId: created.id } }
    expect(duplicateClick).toEqual(receipt)
    expect(destination.bots.list().map(({ id }) => id)).toEqual([created.id])
    expect(destination.store.listAutomations().map(({ enabled }) => enabled)).toEqual([false])
    expect(sendToChat).toHaveBeenCalledTimes(1)
    expect(await persistedHome.promise).toBe('first-run-home')
    await destination.store.freezeWritesAsync()

    const restartedDestination = host('destination')
    expect(await restartedDestination.call('bots.offer.lookup', reservation)).toEqual(receipt)
    expect(await restartedSource.call('bots.offer.settle', receipt)).toEqual(receipt)
    expect(restartedSource.bots.list().map(({ id }) => id)).toEqual([sourceBot.id])
    await restartedDestination.bots.delete({ botId: created.id, deleteFolder: true })
    const deleted = { reservation, result: { state: 'deleted', botId: created.id } }
    expect(await restartedDestination.call('bots.offer.create', submit)).toEqual(deleted)
    expect(await restartedSource.call('bots.offer.settle', deleted)).toEqual(deleted)
    expect(await restartedSource.call('bots.offer.settle', receipt)).toEqual(deleted)
    expect(sendToChat).toHaveBeenCalledTimes(1)
  })

  it('rolls back an incomplete template and fences delayed submits before permitting a local retry', async () => {
    const { source, destination, reserve } = await pairedHosts()
    const reservation = await reserve(template)
    const createSchedule = destination.runtime.createAutomation.bind(destination.runtime)
    const readWorkspaces = destination.store.getFolderWorkspaces.bind(destination.store)
    let siblingId: string | undefined
    vi.spyOn(destination.runtime, 'createAutomation').mockImplementationOnce(async (...args) => {
      expect(destination.store.getBots()).toEqual([])
      expect(destination.store.getBotsIncludingPending()).toHaveLength(1)
      await createSchedule(...args)
      const [workspace] = readWorkspaces()
      siblingId = destination.store.createFolderWorkspace(workspace).id
      vi.spyOn(destination.store, 'getFolderWorkspaces').mockImplementation(() =>
        readWorkspaces().toReversed()
      )
      throw new Error('schedule failed')
    })
    await expect(
      destination.call('bots.offer.create', { reservation, create: template })
    ).rejects.toThrow('schedule failed')
    expect(destination.store.getBotsIncludingPending()).toEqual([])
    expect(destination.store.listAutomations()).toEqual([])
    expect(destination.store.getFolderWorkspaces().map(({ id }) => id)).toEqual([siblingId])
    expect(readdirSync(destination.home)).toEqual([])
    expect(sendToChat).not.toHaveBeenCalled()
    await expect(source.call('bots.create', { ...create, fromOffer: offer })).rejects.toThrow()
    const abandoned = { reservation, result: { state: 'abandoned' } }
    expect(await destination.call('bots.offer.lookup', reservation)).toEqual(abandoned)
    await destination.store.freezeWritesAsync()
    const restarted = host('destination')
    expect(await restarted.call('bots.offer.abandon', reservation)).toEqual(abandoned)
    expect(await source.call('bots.offer.settle', abandoned)).toBeNull()
    const local = await source.call('bots.create', { ...create, fromOffer: offer })
    expect(await source.call('bots.create', { ...create, fromOffer: offer })).toEqual(local)
    expect(await restarted.call('bots.offer.create', { reservation, create: template })).toEqual(
      abandoned
    )
    expect(source.bots.list().map(({ name }) => name)).toEqual([sourceBot.name, create.name])
  })

  it('finishes interrupted template rollback after restart', async () => {
    const { destination, reserve } = await pairedHosts()
    const reservation = await reserve(template)
    const submit = { reservation, create: template }
    vi.spyOn(destination.runtime, 'createAutomation').mockRejectedValueOnce(
      new Error('schedule failed')
    )
    vi.spyOn(destination.bots, 'delete').mockRejectedValueOnce(new Error('cleanup interrupted'))
    await expect(destination.call('bots.offer.create', submit)).rejects.toThrow(
      'cleanup interrupted'
    )
    expect(destination.store.getBotsIncludingPending()).toHaveLength(1)
    await destination.store.freezeWritesAsync()
    const restarted = host('destination')
    expect(await restarted.call('bots.offer.create', submit)).toEqual({
      reservation,
      result: { state: 'abandoned' }
    })
    expect(restarted.store.getBotsIncludingPending()).toEqual([])
    expect(restarted.store.getFolderWorkspaces()).toEqual([])
    expect(sendToChat).not.toHaveBeenCalled()
  })

  it('recovers a durable allocation interrupted immediately after creating its directory', async () => {
    const { destination, reserve } = await pairedHosts({
      ...localBotHomeFilesystem,
      reserveDirectory: async (path) => {
        await localBotHomeFilesystem.reserveDirectory(path)
        throw new Error('allocation interrupted')
      }
    })
    const reservation = await reserve()
    const submit = { reservation, create }
    await expect(destination.call('bots.offer.create', submit)).rejects.toThrow(
      'allocation interrupted'
    )
    expect(readdirSync(destination.home)).toHaveLength(1)
    await destination.store.freezeWritesAsync()
    const restarted = host('destination')
    expect(await restarted.call('bots.offer.create', submit)).toEqual({
      reservation,
      result: { state: 'abandoned' }
    })
    expect(readdirSync(restarted.home)).toEqual([])
    expect(restarted.store.getBotsIncludingPending()).toEqual([])
  })

  it('keeps an ordinary offer quiet across create and lookup', async () => {
    const { destination, reserve } = await pairedHosts()
    const reservation = await reserve()
    const created = await destination.call('bots.offer.create', { reservation, create })
    expect(await destination.call('bots.offer.lookup', reservation)).toEqual(created)
    const [bot] = destination.bots.list()
    expect(bot.firstRun).toBeUndefined()
    expect(bot.remoteOfferKickoff).toBeUndefined()
    expect(sendToChat).not.toHaveBeenCalled()
  })

  it('keeps a refused kickoff pending and retries it only when Bots is enabled', async () => {
    const { destination, reserve } = await pairedHosts()
    const reservation = await reserve(template)
    sendToChat.mockResolvedValueOnce({
      outcome: {
        kind: 'refused',
        refusal: { code: 'agent_session_checkpoint_stale', message: 'Chat changed.' }
      }
    })
    const refused = Promise.withResolvers<void>()
    const warning = vi.spyOn(console, 'warn').mockImplementationOnce(() => refused.resolve())
    const created = await destination.call('bots.offer.create', { reservation, create: template })
    await refused.promise
    warning.mockRestore()
    destination.store.updateSettings({ botsEnabled: false })
    const disabled = Promise.withResolvers<void>()
    const refusal = vi.spyOn(console, 'warn').mockImplementationOnce(() => disabled.resolve())
    expect(await destination.call('bots.offer.lookup', reservation)).toEqual(created)
    await disabled.promise
    refusal.mockRestore()
    expect(sendToChat).toHaveBeenCalledTimes(1)
    destination.store.updateSettings({ botsEnabled: true })
    expect(await destination.call('bots.offer.lookup', reservation)).toEqual(created)
    expect(sendToChat).toHaveBeenCalledTimes(2)
  })

  it('publishes the durable reservation and lets a client recover a lost reserve reply and retry', async ({
    onTestFinished
  }) => {
    const { source, destination, reserve } = await pairedHosts()
    const markers: (string | undefined)[] = []
    const stop = source.runtime.onClientEvent((event) => {
      if (event.type === 'botsChanged' && event.botIds?.includes(offer.botId)) {
        const saved = readPersistedState(join(dirname(source.home), 'karas-data.json'))
        const proposer = saved.bots?.find(({ id }) => id === offer.botId)
        markers.push(
          proposer?.acceptedOffers?.find(({ offerId }) => offerId === offer.offerId)?.botId
        )
      }
    })
    onTestFinished(stop)
    await reserve() // The first reply never reaches the client.
    await vi.waitFor(() => expect(markers[0]).toBeDefined())
    const { reservation } = z
      .object({ reservation: BotRemoteOfferReservation })
      .parse(await source.call('bots.offer.reservation', offer))
    expect(markers).toEqual([reservation.attemptId])
    const abandoned = await destination.call('bots.offer.abandon', reservation)
    expect(await source.call('bots.offer.settle', abandoned)).toBeNull()
    await vi.waitFor(() => expect(markers).toEqual([reservation.attemptId, undefined]))
    const next = await reserve()
    expect(next.attemptId).not.toBe(reservation.attemptId)
    await expect(source.call('bots.offer.settle', abandoned)).rejects.toThrow('current reservation')
    expect(await destination.call('bots.offer.create', { reservation, create })).toEqual(abandoned)
    expect(
      await destination.call('bots.offer.create', { reservation: next, create })
    ).toMatchObject({
      result: { state: 'created' }
    })
    expect(destination.bots.list()).toHaveLength(1)
  })

  it('publishes one change per source mutation and stays silent on replay', async () => {
    const { source, reserve } = await pairedHosts()
    let changes = 0
    const stop = source.runtime.onClientEvent((event) => {
      if (event.type === 'botsChanged' && event.botIds?.includes(offer.botId)) {
        changes += 1
      }
    })
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const notices = async () => {
      await vi.runOnlyPendingTimersAsync()
      return changes
    }
    try {
      vi.spyOn(source.store, 'flushPendingOrThrowAsync').mockRejectedValueOnce(
        new Error('checkpoint failed')
      )
      await expect(reserve()).rejects.toThrow('checkpoint failed')
      expect(await notices()).toBe(0)
      const reservation = await reserve()
      expect(await notices()).toBe(1)
      expect(await reserve()).toEqual(reservation)
      expect(await notices()).toBe(1)

      const receipt = { reservation, result: { state: 'created', botId: 'destination-bot' } }
      vi.spyOn(source.store, 'flushPendingOrThrowAsync').mockRejectedValueOnce(
        new Error('checkpoint failed')
      )
      await expect(source.call('bots.offer.settle', receipt)).rejects.toThrow('checkpoint failed')
      expect(await notices()).toBe(1)
      expect(await source.call('bots.offer.settle', receipt)).toEqual(receipt)
      expect(await notices()).toBe(2)
      expect(await source.call('bots.offer.settle', receipt)).toEqual(receipt)
      expect(await notices()).toBe(2)

      const absent = { ...reservation, offer: { ...offer, offerId: 'absent' } }
      expect(
        await source.call('bots.offer.settle', {
          reservation: absent,
          result: { state: 'abandoned' }
        })
      ).toBeNull()
      expect(await notices()).toBe(2)
    } finally {
      stop()
      vi.useRealTimers()
    }
  })

  it('refuses a wrong installation, changed parameters, and callers without owner authority', async () => {
    const { source, destination, reserve } = await pairedHosts()
    const reservation = await reserve()
    const submit = { reservation, create }
    await expect(source.call('bots.offer.create', submit)).rejects.toThrow(
      'different Karas installation'
    )
    await expect(
      destination.call('bots.offer.create', { reservation, create: { ...create, name: 'Edited' } })
    ).rejects.toThrow('do not match')
    for (const caller of [
      { caller: LOCAL_CLI_RPC_CALLER },
      { caller: { kind: 'paired-device', deviceId: 'agent', agent: true } } as const,
      { clientKind: 'runtime' } as const
    ]) {
      const denied = {
        ok: false,
        error: { code: 'invalid_argument', message: expect.stringContaining('Only your owner') }
      }
      expect(await destination.rpc('bots.offer.create', submit, caller)).toMatchObject(denied)
      expect(await destination.rpc('bots.offer.lookup', reservation, caller)).toMatchObject(denied)
      expect(await destination.rpc('bots.offer.abandon', reservation, caller)).toMatchObject(denied)
      expect(await source.rpc('bots.offer.reservation', offer, caller)).toMatchObject(denied)
      expect(
        await source.rpc(
          'bots.offer.reserve',
          { offer, destinationInstallationId: DESTINATION_ID, create },
          caller
        )
      ).toMatchObject(denied)
      expect(
        await source.rpc(
          'bots.offer.settle',
          {
            reservation,
            result: { state: 'abandoned' }
          },
          caller
        )
      ).toMatchObject(denied)
    }
    expect(await destination.call('bots.offer.lookup', reservation)).toBeNull()
    expect(destination.bots.list()).toEqual([])
    expect(await source.call('bots.offer.reservation', offer)).toEqual({ reservation })
  })
})
