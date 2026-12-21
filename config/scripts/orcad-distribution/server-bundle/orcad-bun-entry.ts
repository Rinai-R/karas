import process from 'node:process'
import {
  isOrcaInternalChildName,
  KARAS_INTERNAL_CHILD_FLAG
} from '../../../../src/shared/runtime/orcad-internal-child'

async function bootOrcadBunBinary(): Promise<void> {
  if (process.argv[2] === KARAS_INTERNAL_CHILD_FLAG) {
    const childName = process.argv[3] ?? ''
    const remainingArgs = process.argv.slice(4)
    if (!isOrcaInternalChildName(childName)) {
      process.stderr.write(`Unknown internal Karas child target: ${childName}\n`)
      process.exit(1)
    }
    if (childName === 'cli') {
      process.argv = [process.argv[0] ?? process.execPath, process.execPath, ...remainingArgs]
      const cliCwd =
        typeof process.env.KARAS_CLI_CWD === 'string' && process.env.KARAS_CLI_CWD.length > 0
          ? process.env.KARAS_CLI_CWD
          : process.cwd()
      if (remainingArgs[0] === 'mcp' && remainingArgs[1] === 'stdio-bridge') {
        const { main } = await import('../../../../src/cli/index')
        await main(remainingArgs, cliCwd)
      } else {
        await import('../../../../src/cli/runtime/app-launch/packaged-cli-interpreter')
        const { runCliExecutable } = await import('../../../../src/cli/cli-main')
        await runCliExecutable(remainingArgs, cliCwd)
      }
      return
    }
    const { dispatchOrcadInternalMainChild } = await import('./orcad-internal-child-dispatch')
    await dispatchOrcadInternalMainChild(childName, remainingArgs)
    return
  }

  await import('../../../../src/main/orcad/main')
}

void bootOrcadBunBinary().catch((error: unknown) => {
  console.error('[karasd-bun] Fatal startup error:', error)
  process.exit(1)
})
