import { describe, expect, it } from 'vitest'
import { type Point, reading, stretches, thin, ticks } from '../src/kit/Chart'
import { scaleBar } from '../src/map/scale'

describe('charts', () => {
  it('marks round values and nothing outside', () => {
    expect(ticks(0, 31, 4)).toEqual([0, 10, 20, 30])
    expect(ticks(-1.2, 0.9, 5)).toEqual([-1, -0.5, 0, 0.5])
    expect(ticks(0, 0.7, 7)).toEqual([0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7])
    expect(ticks(5, 5, 4)).toEqual([5])
  })
  it('counts time by halves and quarters of a minute', () => {
    expect(ticks(0, 100, 5, [1, 2, 5, 10, 15, 30, 60])).toEqual([0, 30, 60, 90])
  })
  it('keeps the peaks and the gaps when it draws fewer points', () => {
    const points = Array.from({ length: 1000 }, (_, i): Point => [i, i === 517 ? 90 : i > 700 ? null : 5])
    const drawn = thin(points, (x) => Math.floor(x / 100))
    expect(drawn.length).toBeLessThan(50)
    expect(drawn).toContainEqual([517, 90])
    expect(stretches(drawn).length).toBe(1)
    expect(drawn.at(-1)?.[1]).toBeNull()
  })
  it('never joins what is on both sides of a gap', () => {
    const points: Point[] = [
      [0, 1],
      [1, 2],
      [2, null],
      [3, 4],
      [4, null],
      [5, 6],
      [6, 7],
    ]
    expect(stretches(points)).toEqual([
      [
        [0, 1],
        [1, 2],
      ],
      [[3, 4]],
      [
        [5, 6],
        [6, 7],
      ],
    ])
  })
  it('reads what the instrument was showing, also inside a gap', () => {
    const points: Point[] = [
      [0, 1],
      [10, 2],
      [20, null],
      [30, 4],
    ]
    expect([5, 10, 25, 31].map((x) => reading(points, x)?.[1])).toEqual([1, 2, null, 4])
    expect(reading(points, -1)).toBeUndefined()
  })
})

it('writes the scale of a map with a round distance that fits', () => {
  expect(scaleBar(1, 110)).toEqual({ metres: 100, width: 100 })
  expect(scaleBar(0.3, 110)).toMatchObject({ metres: 20 })
  expect(scaleBar(40, 110)).toMatchObject({ metres: 2000 })
})
