import { appStoreActions } from '@/store/actions'

/** Shows the open bot's panel at its Home tab, where Needs you leads, and moves focus into it.
 *  Call once the bot's page is open; the panel mounts a frame or two later. */
export function revealBotHome(): void {
  appStoreActions.setRightSidebarTab('bot-activity')
  appStoreActions.setRightSidebarOpen(true)
  let frames = 0
  const focusPanel = (): void => {
    const panel = document.querySelector<HTMLElement>('[data-bot-home-panel]')
    if (panel) {
      panel.focus({ preventScroll: true })
    } else if (++frames < 30) {
      requestAnimationFrame(focusPanel)
    }
  }
  requestAnimationFrame(focusPanel)
}
