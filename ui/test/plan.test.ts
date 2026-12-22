import { describe, expect, it } from 'vitest'
import { lowSpans } from '../src/maps/plan/Below'
import { curtainKey } from '../src/maps/plan/curtain'
import { place } from '../src/maps/plan/read'
import { type Touch, taps } from '../src/maps/plan/tap'

const at = (pointerId: number, clientX: number, timeStamp: number): Touch => ({
  pointerId,
  clientX,
  clientY: 100,
  timeStamp,
})

describe('a tap on the map', () => {
  it('is one still, brief finger', () => {
    const contact = taps()
    contact.down(at(1, 100, 0), true)
    expect(contact.up(at(1, 103, 120))).toBe(true)
  })

  it('is not a pan, a long press or a press on a pin', () => {
    const pan = taps()
    pan.down(at(1, 100, 0), true)
    pan.move(at(1, 140, 50))
    expect(pan.up(at(1, 100, 90))).toBe(false)
    const rest = taps()
    rest.down(at(1, 100, 0), true)
    expect(rest.up(at(1, 100, 900))).toBe(false)
    const pin = taps()
    pin.down(at(1, 100, 0), false)
    expect(pin.up(at(1, 100, 100))).toBe(false)
  })

  it('never comes from releasing the finger that stayed still during a pinch', () => {
    const contact = taps()
    contact.down(at(1, 100, 0), true)
    contact.down(at(2, 200, 20), true)
    contact.move(at(2, 260, 100))
    expect(contact.up(at(2, 260, 150))).toBe(false)
    expect(contact.up(at(1, 100, 200))).toBe(false)
    // The next finger starts clean.
    contact.down(at(3, 300, 800), true)
    expect(contact.up(at(3, 300, 900))).toBe(true)
  })

  it('is spoiled by zooming with the wheel and counted once when doubled', () => {
    const contact = taps()
    contact.down(at(1, 100, 0), true)
    contact.wheel()
    expect(contact.up(at(1, 100, 50))).toBe(false)
    contact.down(at(2, 100, 1000), true)
    expect(contact.up(at(2, 100, 1050))).toBe(true)
    contact.down(at(3, 104, 1150), true)
    expect(contact.up(at(3, 104, 1200))).toBe(false)
  })
})

describe('the curtain', () => {
  it('takes its own keys and leaves the rest', () => {
    expect(curtainKey('ArrowLeft', false)).toEqual({ step: -1, coarse: false })
    expect(curtainKey('ArrowRight', true)).toEqual({ step: 1, coarse: true })
    expect(curtainKey('Enter', false)).toEqual({ to: 50 })
    expect(curtainKey('ArrowUp', false)).toBeNull()
    expect(curtainKey('+', false)).toBeNull()
  })
})

describe('typed coordinates', () => {
  it('reads both decimal marks and refuses what is off the globe', () => {
    expect(place('40.5, -3.6')).toEqual({ lat: 40.5, lon: -3.6 })
    expect(place('40,5; -3,6')).toEqual({ lat: 40.5, lon: -3.6 })
    expect(place('40,5 -3,6')).toEqual({ lat: 40.5, lon: -3.6 })
    expect(place('91, 0')).toBeNull()
    expect(place('40.5')).toBeNull()
  })
})

describe('the low stretches of the profile', () => {
  it('joins neighbouring columns', () => {
    const dist = [0, 10, 20, 30, 40]
    expect(lowSpans({ dist, low: [false, true, true, false, true] })).toEqual([
      [10, 20],
      [40, 40],
    ])
  })
})
