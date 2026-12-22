import { closeLayer } from '../kit/overlay'
import { type Nav, post } from './client'

/** The gamepad inside pages, the pause and questions: the cross moves the focus, A presses, B goes back. */

const FOCUSABLE = ['button', 'input', 'select', 'textarea']
  .map((tag) => `${tag}:not(:disabled)`)
  .concat('summary', 'a[href]', '[tabindex="0"]')
  .join()

export function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLTextAreaElement ||
    (target instanceof HTMLInputElement && !['range', 'checkbox', 'radio', 'button'].includes(target.type)) ||
    target instanceof HTMLSelectElement
  )
}

/** One Esc, one layer: the field, then what the page opened. `false`: the rest is up to the core. */
export function closeOwn(): boolean {
  const inside = document.activeElement
  if (typing(inside)) {
    ;(inside as HTMLElement).blur()
    return true
  }
  return closeLayer()
}

type Box = Pick<DOMRect, 'left' | 'right' | 'top' | 'bottom'>

/**
 * The control that way, or −1. What is straight ahead wins over what is closer
 * but to one side.
 */
export function nearest(from: Box, all: Box[], way: Nav): number {
  const across = way === 'left' || way === 'right'
  let best = -1
  let least = Number.POSITIVE_INFINITY
  all.forEach((to, i) => {
    const ahead = {
      left: from.left - to.right,
      right: to.left - from.right,
      up: from.top - to.bottom,
      down: to.top - from.bottom,
      ok: -1e9,
      back: -1e9,
    }[way]
    // Neighbours that share an edge overlap by a pixel or two.
    if (ahead < -4) return
    const aside = across
      ? Math.max(0, to.top - from.bottom, from.top - to.bottom)
      : Math.max(0, to.left - from.right, from.left - to.right)
    const cost = Math.max(0, ahead) + aside * 3
    if (cost < least) {
      least = cost
      best = i
    }
  })
  return best
}

/** A hidden radio is as large as the label the pilot sees. */
function box(el: Element): DOMRect {
  const label = el.classList.contains('sr-only') ? el.closest('label') : null
  return (label ?? el).getBoundingClientRect()
}

function reachable(): HTMLElement[] {
  const top = [...document.querySelectorAll('dialog[open]')].at(-1) ?? document
  return [...top.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((el) => {
    const { width, height } = box(el)
    return width && height && (el.tagName === 'SUMMARY' || !el.closest('details:not([open])'))
  })
}

function change(el: Element) {
  for (const kind of ['input', 'change']) el.dispatchEvent(new Event(kind, { bubbles: true }))
}

/** Left and right on a ruler or a list move its value. */
function adjust(el: Element, by: 1 | -1): boolean {
  if (el instanceof HTMLInputElement && el.type === 'range') {
    // A ruler with very fine steps says how many of them one press is.
    const steps = Number(el.dataset.steps ?? 1)
    if (by > 0) el.stepUp(steps)
    else el.stepDown(steps)
  } else if (el instanceof HTMLSelectElement) {
    let next = el.selectedIndex + by
    while (el.options[next]?.disabled) next += by
    if (!el.options[next]) return true
    el.selectedIndex = next
  } else return false
  change(el)
  return true
}

export function navigate(way: Nav) {
  document.documentElement.classList.add('pad')
  // What has the focus may want the cross for itself: a map, once it is held.
  const own = new CustomEvent('nav', { detail: way, bubbles: true, cancelable: true })
  if (document.activeElement && !document.activeElement.dispatchEvent(own)) return
  if (way === 'back') {
    if (closeOwn()) return
    for (const d of [true, false]) post({ t: 'key', k: 'Escape', d })
    return
  }
  const all = reachable()
  const here = all.find((el) => el === document.activeElement)
  if (!here) {
    // Lost or never set: start where the page starts, not in the menu.
    ;(all.find((el) => el.closest('main, dialog')) ?? all[0])?.focus()
    return
  }
  if (way === 'ok') {
    here.click()
    return
  }
  if ((way === 'left' || way === 'right') && adjust(here, way === 'right' ? 1 : -1)) return
  const others = all.filter((el) => el !== here)
  const next = others[nearest(box(here), others.map(box), way)]
  if (next) next.focus()
  else if (way === 'up' || way === 'down') {
    // Nothing to press that way, but there may be more to read.
    const page = here.closest('.overflow-y-auto') ?? document.querySelector('main .overflow-y-auto')
    page?.scrollBy({ top: page.clientHeight * (way === 'up' ? -0.6 : 0.6) })
  }
}
