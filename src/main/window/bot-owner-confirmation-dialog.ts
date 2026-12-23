// @protected-copy: the owner must see the exact operation the local CLI requested.
import type { installBotOwnerPrompt } from '../runtime/rpc/methods/bot-owner-confirmation'
import { translateMain } from '../i18n/main-i18n'
import {
  canConfirmInWindow,
  confirmPluginAction
} from '../plugins/consent/plugin-action-confirmation'
import { fullAppWindows } from './app-window-registry'

function displayChoice(value: string): string {
  return JSON.stringify(value).replace(
    /[\p{Bidi_Control}\p{Zl}\p{Zp}]/gu,
    (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`
  )
}

export const confirmBotOwnerAction: Parameters<typeof installBotOwnerPrompt>[1] = async (
  request,
  signal
) => {
  const visible = fullAppWindows().filter(({ window }) => canConfirmInWindow(window))
  const parent = visible.find(({ window }) => window.isFocused()) ?? visible[0]
  if (!parent) {
    return 'unavailable'
  }
  let message: string
  let operation: string
  if (request.method === 'bots.create') {
    message = translateMain('bots.ownerConfirmation.create', 'Allow the local CLI to create a bot?')
    operation = translateMain(
      'bots.ownerConfirmation.createDetail',
      'Create {{name}} with agent {{agent}} and Home {{surface}}.',
      {
        name: displayChoice(request.params.name),
        agent: request.params.agent ?? 'claude',
        surface: request.params.surface ?? 'chat'
      }
    )
  } else if ('launch' in request.params.updates) {
    const { launch } = request.params.updates
    const standard = translateMain('bots.ownerConfirmation.defaultChoice', 'Default')
    message = translateMain(
      'bots.ownerConfirmation.launch',
      'Allow the local CLI to change a terminal bot’s model or effort?'
    )
    operation = translateMain(
      'bots.ownerConfirmation.launchDetail',
      'Bot {{id}} will use model {{model}} and effort {{effort}}.',
      {
        id: request.params.botId,
        model: launch.model ? displayChoice(launch.model) : standard,
        effort: launch.options?.effort ? displayChoice(launch.options.effort) : standard
      }
    )
  } else {
    message = translateMain(
      'bots.ownerConfirmation.update',
      'Allow the local CLI to change a bot’s Home?'
    )
    operation = translateMain(
      'bots.ownerConfirmation.updateDetail',
      'Set Home for bot {{id}} to {{surface}}.',
      { id: request.params.botId, surface: request.params.updates.surface }
    )
  }
  const detail =
    request.method === 'bots.update' && request.params.confirmClose
      ? [
          operation,
          translateMain(
            'bots.ownerConfirmation.close',
            'Close the current Home at generation {{generation}}. This can interrupt work and discard unsent input.',
            { generation: request.params.expectedGeneration }
          )
        ].join('\n\n')
      : operation
  const { answer } = await confirmPluginAction(
    parent.window,
    {
      message,
      detail,
      confirmLabel: translateMain('bots.ownerConfirmation.allowOnce', 'Allow once')
    },
    signal
  )
  return answer
}
