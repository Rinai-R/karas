import { expect, it } from 'vitest'
import { createGithubReleaseUpdateSource } from './github-release-update-source'

it('finds the published Karas APK when the newest Android tag has no release yet', async () => {
  const api = 'https://api.github.com/repos/Rinai-R/karas'
  const url = 'https://github.com/Rinai-R/karas/releases/tag/android-v1.2.3'
  const source = createGithubReleaseUpdateSource(async (input) => {
    if (input === `${api}/git/matching-refs/tags/android-v`) {
      return Response.json([
        { ref: 'refs/tags/android-v1.2.4' },
        { ref: 'refs/tags/android-v1.2.3' }
      ])
    }
    if (input === `${api}/releases/tags/android-v1.2.3`) {
      return Response.json({ draft: false, html_url: url, assets: [{ name: 'karas.apk' }] })
    }
    return new Response(null, { status: 404 })
  }, 'android-v')

  await expect(source.check('1.2.2', new AbortController().signal)).resolves.toEqual({
    kind: 'available',
    version: '1.2.3',
    url
  })
})
