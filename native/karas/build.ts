import { mkdir } from 'node:fs/promises'
import { join } from 'node:path'

// Pure-native desktop build only compiles the two runtime Node sidecars embedded
// into the Go binary: transcript live extension and encrypted mobile relay host.
const root = import.meta.dir
await mkdir(join(root, 'dist'), { recursive: true })

for (const [entry, path] of [
  ['internal/transcript/live.ts', 'live.mjs'],
  ['relay/host.ts', 'relay.mjs'],
] as const) {
  const bundle = await Bun.build({
    entrypoints: [join(root, entry)],
    target: 'node',
    loader: { '.md': 'text' },
    format: 'esm',
    minify: true,
    throw: true,
  })
  await Bun.write(join(root, 'dist', path), bundle.outputs[0])
}
