import {
  KARAS_AGENT_SESSION_SPAWN_TOKEN_ENV,
  readInjectedAgentSessionId,
  readInjectedBotToken
} from '../../shared/agent-session/lifecycle/launch/agent-session-caller-env'
import { getOptionalStringFlag, getRequiredStringFlag } from '../arguments/flags'
import { readApiKeyFromStdin } from '../arguments/stdin-api-key'
import type { CommandHandler } from '../dispatch/dispatch'
import { printResult } from '../output/command-result-output'
import { RuntimeClientError } from '../runtime/connection/types'

function privateCommand(action?: string): CommandHandler {
  return async ({ flags, client, json }) => {
    const sessionId = readInjectedAgentSessionId()
    const proof =
      process.env.KARAS_PRIVATE_PROOF ??
      (action ? undefined : process.env[KARAS_AGENT_SESSION_SPAWN_TOKEN_ENV])
    delete process.env.KARAS_PRIVATE_PROOF
    const botId = getOptionalStringFlag(flags, 'bot')
    const caller =
      sessionId && proof && !botId
        ? { sessionId, proof }
        : action && botId && !client.isRemote && !sessionId && !readInjectedBotToken()
          ? {
              botId,
              debugKey: await readApiKeyFromStdin({
                name: 'a private knowledge key',
                maxLength: 256,
                pipeExample: 'cat key.txt | karas bots knowledge list --bot <id>'
              })
            }
          : null
    if (client.isRemote || !caller) {
      throw new RuntimeClientError(
        'invalid_argument',
        'Use your local private Home chat. Personal notes require restricted Pi tools or an authorized local debug key.'
      )
    }
    const request: Record<string, unknown> = {
      action: action ?? getRequiredStringFlag(flags, 'action')
    }
    for (const name of ['source', 'domain', 'cursor', 'path', 'member', 'query']) {
      const value = getOptionalStringFlag(flags, name)
      if (value) {
        request[name] = value
      }
    }
    if (action === 'propose') {
      const input = getRequiredStringFlag(flags, 'proposal')
      try {
        request.proposal = JSON.parse(
          input === '-' ? (process.env.KARAS_PRIVATE_PROPOSAL ?? '') : input
        )
      } catch {
        throw new RuntimeClientError('invalid_argument', 'Expected a JSON proposal.')
      }
    }
    const result = await client.call(action ? 'bots.knowledge' : 'bots.inspect', {
      caller,
      request
    })
    printResult(result, json, (value) => JSON.stringify(value, null, 2))
  }
}

export const BOT_PRIVATE_HANDLERS: Record<string, CommandHandler> = {
  'bots guide': async ({ client, flags, json }) => {
    const sessionId = readInjectedAgentSessionId()
    const botToken = sessionId || client.isRemote ? undefined : readInjectedBotToken()
    const result = await client.call<{ text: string }>('bots.guide', {
      topic: getRequiredStringFlag(flags, 'topic'),
      ...(botToken ? { botToken } : { sessionId })
    })
    printResult(result, json, (value) => value.text)
  },
  'bots inspect': privateCommand(),
  'bots knowledge list': privateCommand('list'),
  'bots knowledge query': privateCommand('query'),
  'bots knowledge read': privateCommand('read'),
  'bots knowledge propose': privateCommand('propose'),
  'bots knowledge proposals': privateCommand('proposals')
}
