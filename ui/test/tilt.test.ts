import { expect, test } from 'vitest'
import { attitude, type Matrix } from '../src/bench/tilt'

/** Where a point of the flat board ends up. */
const at = (m: Matrix, x: number, y: number) => m.map((row) => row[0] * x + row[1] * y)
const RIGHT = [1, 0] as const
const NOSE = [0, -1] as const

test('the board tilts the way the real one does', () => {
  // Positive roll: the right side goes down.
  expect(at(attitude(20, 0, 0), ...RIGHT)[2]).toBeLessThan(-0.3)
  // Positive pitch: the nose goes up.
  expect(at(attitude(0, 20, 0), ...NOSE)[2]).toBeGreaterThan(0.3)
  // A quarter turn to the right: the nose points right.
  expect(at(attitude(0, 0, 90), ...NOSE)[0]).toBeCloseTo(1)
  // Roll and pitch belong to the board, also after it has turned.
  expect(at(attitude(20, 0, 90), ...RIGHT)[2]).toBeLessThan(-0.3)
})
