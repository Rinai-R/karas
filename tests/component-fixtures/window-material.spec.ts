import { expect, test } from '@playwright/test'

// Use Chromium's composited pixels: computed background-color misses the frame behind the card.
for (const opacity of [0.25, 0.55, 1]) {
  test(`window surfaces paint once at ${opacity}`, async ({ page }) => {
    await page.route('**/material-test', (route) =>
      route.fulfill({ contentType: 'text/html', body: '<!DOCTYPE html>' })
    )
    await page.goto('/material-test')
    await page.setContent(`<!DOCTYPE html><html data-window-material="blur" data-window-chrome-translucent
      style="--karas-window-chrome-opacity:.7;--karas-window-surface-opacity:${opacity}">
      <body><div class="app-shell-frame" data-shell-card style="height:320px;isolation:isolate">
        <div data-workspace-shell-content><div data-shell-top-strip style="height:36px"></div>
          <div data-structured-agent-session-overlay-tab-id="chat" aria-hidden="false">
            <div data-native-chat-root class="bg-chat-canvas" style="--chat-canvas:#ffffff;height:50px"></div>
          </div>
          <section data-slot="topic-view" class="bg-background" style="height:50px"></section>
          <div class="settings-view-shell bg-background" style="display:flex;height:50px">
            <aside data-settings-sidebar style="width:100px"></aside><div data-settings-card style="flex:1"></div>
          </div>
          <div class="terminal-pane-root" style="height:50px;--karas-pane-surface:rgba(255,255,255,${opacity})"></div>
        </div>
      </div></body></html>`)
    for (const file of [
      'assets/main.css',
      'components/native-chat/appearance/native-chat-appearance.css'
    ]) {
      await page.addStyleTag({ url: `/src/${file}?direct` })
    }
    const alphas = async () => {
      const png = await page.screenshot({ omitBackground: true, animations: 'disabled' })
      return page.evaluate(async (data) => {
        const image = new Image()
        image.src = `data:image/png;base64,${data}`
        await image.decode()
        const canvas = document.createElement('canvas')
        canvas.width = image.width
        canvas.height = image.height
        const ctx = canvas.getContext('2d')!
        ctx.drawImage(image, 0, 0)
        return [61, 111, 161, 211].map((y) => ctx.getImageData(250, y, 1, 1).data[3])
      }, png.toString('base64'))
    }
    const expected = Math.round(255 * opacity)
    for (const alpha of await alphas()) {
      expect(Math.abs(alpha - expected)).toBeLessThanOrEqual(1)
    }
    await page.evaluate(() => document.documentElement.setAttribute('data-stock-material', ''))
    expect((await alphas())[0]).toBe(255)
    await page.evaluate(() => document.documentElement.setAttribute('data-opacity-preview', ''))
    expect(Math.abs((await alphas())[0] - expected)).toBeLessThanOrEqual(1)
    await page.evaluate(() => document.documentElement.removeAttribute('data-window-material'))
    expect(await alphas()).toEqual([255, 255, 255, 255])
  })
}
