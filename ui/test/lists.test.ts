import { expect, it } from 'vitest'
import { inSight } from '../src/kit/lists'

it('draws the rows in sight and a few more, never beyond the list', () => {
  expect(inSight(0, 600, 60, 10_000)).toEqual([0, 16])
  expect(inSight(60_000, 600, 60, 10_000)).toEqual([994, 1016])
  expect(inSight(599_400, 600, 60, 10_000)).toEqual([9984, 10_000])
  expect(inSight(0, 600, 60, 3)).toEqual([0, 3])
  // The list has just become shorter than where it was scrolled to.
  expect(inSight(60_000, 600, 60, 5)).toEqual([5, 5])
})
