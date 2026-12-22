/** How far a finger may wander and still be a tap, in pixels. */
const SLOP = 8
/** A finger that rests longer than this is holding the map, not tapping it. */
const HOLD_MS = 600
/** A second tap this soon and this close is a double tap, not a second point. */
const DOUBLE_MS = 350
const DOUBLE_PX = 24

export interface Touch {
  pointerId: number
  clientX: number
  clientY: number
  timeStamp: number
  button?: number
}

/**
 * Says whether a contact with the map was a tap: one finger, still, brief. A
 * pan, a pinch, the finger that stayed put while another one pinched and the
 * second half of a double tap never are.
 */
export function taps() {
  const down = new Set<number>()
  let first: Touch | null = null
  let spoiled = false
  let last: Touch | null = null
  const far = (a: Touch, b: Touch, by: number) =>
    Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY) > by
  return {
    /** `onMap`: it landed on the map itself, not on a pin or a button. */
    down(touch: Touch, onMap: boolean) {
      down.add(touch.pointerId)
      if (down.size > 1) spoiled = true
      else {
        first = touch
        spoiled = !onMap || (touch.button ?? 0) !== 0
      }
    },
    move(touch: Touch) {
      if (first?.pointerId === touch.pointerId && far(first, touch, SLOP)) spoiled = true
    },
    up(touch: Touch): boolean {
      this.move(touch)
      down.delete(touch.pointerId)
      const tap =
        !spoiled &&
        down.size === 0 &&
        first?.pointerId === touch.pointerId &&
        touch.timeStamp - first.timeStamp <= HOLD_MS
      if (down.size === 0) first = null
      if (!tap) return false
      const double = !!last && touch.timeStamp - last.timeStamp < DOUBLE_MS && !far(last, touch, DOUBLE_PX)
      last = touch
      return !double
    },
    /** Zooming while a finger rests: that finger is not tapping. */
    wheel() {
      spoiled = true
    },
    cancel(touch: Touch) {
      down.delete(touch.pointerId)
      spoiled = true
      if (down.size === 0) first = null
    },
  }
}
