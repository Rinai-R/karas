// Resolve third-party packages from this adapter even without the Electron workspace installed.
await Bun.build({
  entrypoints: ['./remote-link.ts'],
  outdir: './dist',
  packages: 'external',
  target: 'browser',
  define: { fetch: 'relayFetch' },
  banner: "import { relayFetch } from '../network.ts'"
})
