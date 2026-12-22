import { describe, expect, it } from 'vitest'
import { keyName } from '../src/bridge/keys'
import { nearest } from '../src/bridge/nav'

/** left, top, width, height */
const box = (left: number, top: number, w = 40, h = 40) => ({ left, top, right: left + w, bottom: top + h })

describe('the cross of the gamepad', () => {
  const here = box(100, 100)
  it('takes what is straight ahead before what is closer but to one side', () => {
    const all = [box(150, 200), box(300, 100)]
    expect(nearest(here, all, 'right')).toBe(1)
    expect(nearest(here, all, 'down')).toBe(0)
  })
  it('goes to the next row of a list even when it is much wider', () => {
    expect(nearest(here, [box(0, 144, 900)], 'down')).toBe(0)
  })
  it('counts buttons that share an edge as neighbours', () => {
    expect(nearest(here, [box(138, 100)], 'right')).toBe(0)
  })
  it('stays when there is nothing that way', () => {
    expect(nearest(here, [box(300, 100)], 'left')).toBe(-1)
    expect(nearest(here, [], 'up')).toBe(-1)
  })
})

it('names keys by what they print, and by their place on other alphabets', () => {
  expect(keyName({ key: 'w', code: 'KeyZ' })).toBe('W')
  expect(keyName({ key: 'ц', code: 'KeyW' })).toBe('W')
  expect(keyName({ key: '&', code: 'Digit1' })).toBe('1')
  expect(keyName({ key: ' ', code: 'Space' })).toBe('Space')
  expect(keyName({ key: 'ArrowUp', code: 'ArrowUp' })).toBe('ArrowUp')
})
