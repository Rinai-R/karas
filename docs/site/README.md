# @karas/docs

The Karas product documentation lives in `content/docs/` and runs locally at `/docs`.

This package is a **self-contained Next.js app**. It is intentionally **not** a root monorepo workspace member, so installing Electron app dependencies does not pull Next/fumadocs.

## Local development

Use Node.js 24 and the pnpm version pinned in `package.json`.

```bash
cd docs/site
pnpm install
pnpm dev
```

Open [http://localhost:3004/docs](http://localhost:3004/docs).

## Linting

Run `pnpm lint` inside this directory. The isolated Oxlint
configuration keeps the native equivalents of the previous Next.js, React,
React hooks and accessibility checks at their existing severities, including
alt text on Next.js `Image` components. Generated Next.js and MDX output is
excluded. Oxlint also reports its default correctness warnings.

The migration does not provide equivalents for React's deprecated-API check,
React Compiler configuration/gating diagnostics, or Next.js's relative
`location.assign` advisory. JSX variable-use bookkeeping is handled by Oxlint's
parser. Keep TypeScript and the production Next.js build in the validation
workflow; this is not a claim of complete ESLint rule parity.

## Production build

```bash
cd docs/site
pnpm install
pnpm build
pnpm start
```

`pnpm start` serves the production build on port 3004. Paths:

| Path                | Purpose                                                       |
| ------------------- | ------------------------------------------------------------- |
| `/`                 | Redirects to `/docs`                                          |
| `/robots.txt`       | Blocks crawling on standalone `*.vercel.app` origins          |
| `/docs`             | Docs index                                                    |
| `/docs/...`         | Nested doc pages from `content/docs`                          |
| `/docs/api/search`  | CDN-cached Fumadocs search index                              |
| `/docs/og/...`      | Per-page Open Graph PNG image route (1200×630)                |
| `/docs/sitemap.xml` | XML sitemap with per-page `lastModified` timestamps           |
| `/docs/llms.txt`    | Structured AI/LLM documentation index                         |
| `/docs/raw/...`     | Clean raw Markdown per page (`X-Robots-Tag: noindex, follow`) |

## Layout

- `content/docs/` — MDX pages + `meta.json` navigation
- `public/docs/` — docs-only media, logo, and favicon (GIFs, posters, screenshots)
- `src/app/docs/` — fumadocs routes, OG images
- `src/components/` — docs-scoped chrome (header/footer/search), not marketing site

## Media budget & large assets

Run `pnpm check:media` to check the media budget and image references. Keep video and GIF binaries out of `public/`. Only reference demo clips when you have configured a media origin and published the files there.

Run `pnpm check:seo` to check the metadata for the site.

## Updating content

Treat the documentation tree as a deliberate publication boundary. Before
importing source material, review the diff for internal references, credentials,
third-party media rights, and feature/version claims, then copy only approved
pages and assets. Keep the app shell and deployment configuration in this
repository so a docs-only pull request can be reviewed and built independently.

## Versioning

`versioning.config.ts` keeps the current unversioned `/docs` URLs stable while
reserving `content/versions/<id>` for future snapshots. Versioned routes are not
live yet; when they are needed, add the corresponding loader/routes and a
version entry.

## Isolation from the desktop app

- Own `package.json` + `pnpm-lock.yaml` under `docs/site/`
- Not listed in the root `pnpm-workspace.yaml`; its own `pnpm-workspace.yaml` makes it a separate workspace root and holds its pnpm settings, which pnpm 12 ignores under `--ignore-workspace`
- Engineering notes remain in repo-root `docs/` — do not confuse with this package
