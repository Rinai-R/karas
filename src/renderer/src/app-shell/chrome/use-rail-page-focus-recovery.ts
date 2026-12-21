import { useEffect } from 'react'
import { useAppStore } from '@/store/index'
import { translate } from '@/i18n/i18n'
import { selectCurrentRailDestination } from '@/components/app-rail/app-rail-destinations'
import { subscribeOverlayCloses } from '@/lib/overlay-interaction/overlay-focus-ownership'
import { hasVisibleOverlay } from '@/lib/overlay-interaction/visible-overlay'

// Lazy pages can take a moment to load; Automations uses the same budget for its own focus.
const RECOVERY_BUDGET_MS = 5000
// The palette restores its focus in a double animation frame; look only after that.
const MIN_FRAMES_BEFORE_RECOVERY = 3
// A page's own focus target, used before its first control.
const DECLARED_PAGE_FOCUS_TARGET =
  '[data-automations-page-title], [data-automations-page-search], [data-rail-page-focus-target]'
const TABBABLE = 'button, [href], input, select, textarea, [tabindex]'

function isUsable(element: HTMLElement): boolean {
  return (
    !element.closest('[inert]') &&
    !element.matches(':disabled') &&
    element.getClientRects().length > 0
  )
}

function resolvePageFocusTarget(column: HTMLElement): HTMLElement | null {
  for (const element of column.querySelectorAll<HTMLElement>(DECLARED_PAGE_FOCUS_TARGET)) {
    if (isUsable(element)) {
      return element
    }
  }
  for (const element of column.querySelectorAll<HTMLElement>(TABBABLE)) {
    if (element.tabIndex >= 0 && isUsable(element)) {
      return element
    }
  }
  return null
}

const OVERLAY_ROLES = '[role="menu"], [role="dialog"], [role="alertdialog"], [role="listbox"]'

/**
 * The overlays that own `element`'s focus: its overlay, plus each parent menu reached through a submenu's trigger
 * (`aria-labelledby`), since a submenu is portaled apart from the menu it belongs to.
 */
function overlaysOwning(element: Element | null): Element[] {
  const owners: Element[] = []
  let node = element
  while (node && owners.length < 6) {
    const overlay = node.closest(OVERLAY_ROLES)
    if (!overlay) {
      break
    }
    owners.push(overlay)
    const triggerId = overlay.getAttribute('aria-labelledby')
    const trigger = triggerId ? document.getElementById(triggerId) : null
    // A dialog is labelled by its own title; only a trigger outside the overlay leads to a parent menu.
    node = trigger && !overlay.contains(trigger) ? trigger : null
  }
  return owners
}

// A rendered page with nothing focusable gets this many frames to settle before focus falls back to the page itself.
const SETTLED_FRAMES_BEFORE_FALLBACK = 10

/** The page column holds the (inert, hidden) terminal workbench plus the active page; true once the page rendered. */
function hasRenderedPage(column: HTMLElement): boolean {
  for (const child of column.children) {
    if (!child.closest('[inert]') && child.childElementCount > 0) {
      return true
    }
  }
  return false
}

function focusPageColumn(column: HTMLElement): void {
  // A page with nothing focusable: hold focus on the page itself rather than the body, only while it has it.
  column.tabIndex = -1
  column.setAttribute('aria-label', translate('appRail.pageRegion', 'Page'))
  const release = (): void => {
    column.removeAttribute('tabindex')
    column.removeAttribute('aria-label')
  }
  column.addEventListener('blur', release, { once: true })
  column.focus({ preventScroll: true })
}

/**
 * A closing overlay can strand keyboard focus on the body. Recover only if nothing else took focus.
 */
export function useRailPageFocusRecovery(pageColumnRef: React.RefObject<HTMLElement | null>): void {
  const railPage = useAppStore(selectCurrentRailDestination)
  useEffect(() => {
    if (!railPage) {
      return
    }
    let frame = 0
    let deadline = 0
    let frames = 0
    let settledFrames = 0
    const disarm = (): void => {
      deadline = 0
      if (frame) {
        cancelAnimationFrame(frame)
        frame = 0
      }
    }
    const tick = (): void => {
      frame = 0
      if (!deadline) {
        return
      }
      const active = document.activeElement
      if ((active && active !== document.body) || performance.now() > deadline) {
        disarm()
        return
      }
      frames += 1
      const column = pageColumnRef.current
      if (frames >= MIN_FRAMES_BEFORE_RECOVERY && column && !hasVisibleOverlay()) {
        const target = resolvePageFocusTarget(column)
        if (target) {
          disarm()
          target.focus({ preventScroll: true })
          return
        }
        // Why: a lazy page renders nothing until its chunk loads; fall back to the page itself only once it has
        // rendered and still offers no control, never while it is loading.
        if (hasRenderedPage(column)) {
          settledFrames += 1
          if (settledFrames >= SETTLED_FRAMES_BEFORE_FALLBACK) {
            disarm()
            focusPageColumn(column)
            return
          }
        }
      }
      frame = requestAnimationFrame(tick)
    }
    const arm = (): void => {
      deadline = performance.now() + RECOVERY_BUDGET_MS
      frames = 0
      settledFrames = 0
      if (!frame) {
        frame = requestAnimationFrame(tick)
      }
    }
    // The overlays that owned focus when it last moved, recorded then, before any teardown: a later close can only
    // strand focus if the closing overlay is one of them.
    let focusOwners = overlaysOwning(document.activeElement)
    // Any focus that lands meanwhile, from the user, a page or a modal, ends this attempt.
    const onFocusIn = (event: FocusEvent): void => {
      focusOwners = overlaysOwning(event.target instanceof Element ? event.target : null)
      disarm()
    }
    document.addEventListener('focusin', onFocusIn, true)
    // Only a real close of an overlay that owned focus can strand it; DOM churn, opens and unrelated dismissals (a
    // control outside the menu that took focus and then went away) never arm this.
    const unsubscribe = subscribeOverlayCloses((owner) => {
      if (owner && focusOwners.some((o) => o === owner || owner.contains(o) || o.contains(owner))) {
        arm()
      }
    })
    return () => {
      disarm()
      unsubscribe()
      document.removeEventListener('focusin', onFocusIn, true)
    }
  }, [pageColumnRef, railPage])
}
