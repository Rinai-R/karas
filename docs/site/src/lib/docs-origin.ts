// Local development uses the same port as the docs dev server.
export const docsOrigin = new URL(process.env.KARAS_DOCS_ORIGIN || 'http://localhost:3004').origin
