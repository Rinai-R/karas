import { join } from 'node:path'
import { buildMobileWebAppBundle } from '../../../config/scripts/build/mobile-web-app/build-mobile-web-app-bundle.mjs'
import { build } from 'esbuild'
import {
  buildOrcadEntry,
  buildOrcadCli,
  ORCAD_BUNDLE_PLUGINS,
  ORCAD_CHILD_ENTRY_POINTS,
  ORCAD_COMMONJS_MODULE_OPTIONS,
  ORCAD_EXTERNAL_MODULES,
  ORCAD_SERVER_BUILD_TARGET,
  orcadChildOutputFilename
} from '../../../config/scripts/orcad-distribution/server-bundle/orcad-entry-build.mjs'

// Run from the repo root so children and the served pages use this checkout.
const dir = process.argv[2]
await buildMobileWebAppBundle({ outDir: join(dir, 'out/mobile-web') })
await buildOrcadEntry(join(dir, 'orcad.js'))
await buildOrcadCli(join(dir, 'cli.js'))
await build({
  ...ORCAD_COMMONJS_MODULE_OPTIONS,
  entryPoints: Object.values(ORCAD_CHILD_ENTRY_POINTS).map((entry) => ({
    in: entry,
    out: orcadChildOutputFilename(entry).slice(0, -3)
  })),
  bundle: true,
  minify: true,
  platform: 'node',
  target: ORCAD_SERVER_BUILD_TARGET,
  format: 'cjs',
  outdir: dir,
  external: ORCAD_EXTERNAL_MODULES,
  plugins: ORCAD_BUNDLE_PLUGINS,
  define: { ...ORCAD_COMMONJS_MODULE_OPTIONS.define, 'process.env.NODE_ENV': '"production"' }
})
