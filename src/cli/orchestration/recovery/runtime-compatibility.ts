import { basename } from 'node:path'
import { RuntimeClientError } from '../../runtime/connection/types'

// A packaged launcher and a shared tool process publish KARAS_CLI_COMMAND as their executable's path.
function compatibilityCommand(
  raw: string | undefined
): 'karas' | 'karas-ide' | 'karas-dev' | undefined {
  const name = basename((raw ?? '').trim().replaceAll('\\', '/'))
    .replace(/\.(exe|cmd)$/i, '')
    .toLowerCase()
  return name === 'karas' || name === 'karas-ide' || name === 'karas-dev' ? name : undefined
}

export function resolveCompatibilityCliCommand(): 'karas' | 'karas-ide' | 'karas-dev' {
  return (
    compatibilityCommand(process.env.KARAS_CLI_COMMAND) ??
    (process.platform === 'linux' ? 'karas-ide' : 'karas')
  )
}

export function resolvePackagedWindowsCompatibilityCommand(): 'karas' | 'karas-ide' | undefined {
  if (process.env.KARAS_WINDOWS_PACKAGED_CLI_LAUNCHER !== '1') {
    return undefined
  }
  const command = compatibilityCommand(process.env.KARAS_CLI_COMMAND)
  if (command === 'karas' || command === 'karas-ide') {
    return command
  }
  throw new RuntimeClientError(
    'invalid_argument',
    'The packaged Karas launcher did not provide a valid resume command. No question was created.'
  )
}

export async function flushOrchestrationStdout(): Promise<void> {
  await new Promise<void>((resolve, reject) => {
    process.stdout.write('', (error) => {
      if (error) {
        reject(error)
      } else {
        resolve()
      }
    })
  })
}

export function isDevCliInvocation(): boolean {
  return (
    process.env.KARAS_DEV_CLI_INVOCATION === '1' ||
    (process.env.KARAS_USER_DATA_PATH?.includes('karas-dev') ?? false)
  )
}

// Linux desktop installs the app CLI as `karas-ide` (GNOME's screen reader owns `karas`), while
// Karas terminals advertise their shim via KARAS_CLI_COMMAND, dev launchers are `karas-dev`, and
// SSH/headless Node CLIs stay `karas`.
export function resolveInvokedCliCommand(): string {
  if (process.platform !== 'linux') {
    return 'karas'
  }
  const configured = process.env.KARAS_CLI_COMMAND?.trim()
  if (configured) {
    return basename(configured)
  }
  if (isDevCliInvocation()) {
    return 'karas-dev'
  }
  return process.env.ELECTRON_RUN_AS_NODE === '1' ? 'karas-ide' : 'karas'
}

// Command lines only: leaves `name:karas`, paths, `karas://`, `karas-ide` and quoted `karas` names intact.
const CLI_COMMAND_WORD = /(^|[\s`(])karas(?=\s|$)/gm
// Recovery prose may embed arbitrary user selector values (e.g. `name:my karas project`); rewrite executable positions only.
const NEXT_STEP_CLI_COMMAND_WORD = /(^|[`$']\s*|\b(?:Run|run)\s+)karas(?=\s|$)/gm

export function withInvokedCliCommand(text: string): string {
  const command = resolveInvokedCliCommand()
  return command === 'karas'
    ? text
    : text.replace(CLI_COMMAND_WORD, (_match, prefix: string) => `${prefix}${command}`)
}

export function withInvokedCliCommandInNextStep(text: string): string {
  const command = resolveInvokedCliCommand()
  return command === 'karas'
    ? text
    : text.replace(NEXT_STEP_CLI_COMMAND_WORD, (_match, prefix: string) => `${prefix}${command}`)
}

export function withInvokedCliCommandInErrorData(data: unknown): unknown {
  if (!data || typeof data !== 'object' || !('nextSteps' in data)) {
    return data
  }
  const rawSteps = (data as { nextSteps?: unknown }).nextSteps
  if (!Array.isArray(rawSteps)) {
    return data
  }
  return {
    ...data,
    nextSteps: rawSteps.map((step) =>
      typeof step === 'string' ? withInvokedCliCommandInNextStep(step) : step
    )
  }
}
