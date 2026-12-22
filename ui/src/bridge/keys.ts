import { signal } from '@preact/signals'
import { closeLayer } from '../kit/overlay'
import { post } from './client'

/**
 * Raw keyboard for the core. The page never turns keys into flight orders: it
 * reports what is held and whether the window has focus, and Rust applies the
 * input gate. Without a heartbeat the core goes back to neutral by itself.
 */
const down = new Set<string>()
/** The «land now» button is being held. */
export const holding = signal(false)
const HEARTBEAT_MS = 50

function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLTextAreaElement ||
    (target instanceof HTMLInputElement && !['range', 'checkbox', 'radio', 'button'].includes(target.type)) ||
    target instanceof HTMLSelectElement
  )
}

/** Letters by what they print; on other alphabets, by where they are. */
function keyName(event: KeyboardEvent): string {
  if (/^[a-z0-9]$/i.test(event.key)) return event.key.toUpperCase()
  const place = /^(?:Key|Digit)(.)$/.exec(event.code)
  return place?.[1] ?? (event.key === ' ' ? 'Space' : event.key)
}

function beat() {
  post({
    t: 'hb',
    down: [...down],
    focus: document.hasFocus(),
    typing: typing(document.activeElement),
    force: holding.value,
  })
}

function release() {
  down.clear()
  holding.value = false
  beat()
}

export function startKeyboard() {
  const onKey = (event: KeyboardEvent) => {
    const name = keyName(event)
    const pressed = event.type === 'keydown'
    if (pressed) down.add(name)
    else down.delete(name)
    const cockpit = document.documentElement.dataset.layer === 'cockpit'
    const inField = typing(event.target)
    // One Esc, one layer: the field, then what the page opened, then the core.
    if (name === 'Escape' && pressed) {
      if (inField) (event.target as HTMLElement).blur()
      if (inField || closeLayer()) {
        event.preventDefault()
        return
      }
    }
    // In the cockpit arrows, Tab and Space belong to the aircraft, not to the page.
    const flight = cockpit && !inField && /^(Arrow|Tab$|Space$)/.test(name)
    if (flight || /^F\d+$/.test(name)) event.preventDefault()
    post({
      t: 'key',
      k: name,
      d: pressed,
      r: event.repeat,
      shift: event.shiftKey,
      ctrl: event.ctrlKey,
      alt: event.altKey,
      meta: event.metaKey,
      typing: inField,
    })
  }
  addEventListener('keydown', onKey, true)
  addEventListener('keyup', onKey, true)
  addEventListener('blur', release)
  addEventListener('focus', beat)
  addEventListener('focusin', beat)
  addEventListener('focusout', beat)
  document.addEventListener('visibilitychange', () => document.hidden && release())
  holding.subscribe(beat)
  let ticks = 0
  setInterval(() => {
    // Held input beats at 20 Hz; an idle page once a second, to say it is alive.
    if (down.size || holding.value || ++ticks % 20 === 0) beat()
  }, HEARTBEAT_MS)
}
