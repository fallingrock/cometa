import { describe, expect, it } from 'vitest'
import { series } from '../src/flights/Charts'
import { matching } from '../src/flights/List'
import { pieces } from '../src/flights/Track'
import type { Data, Row, Sample } from '../src/flights/types'
import { threadPath } from '../src/kit/Thread'

const sample = (at: number, gps = true): Sample => [
  at,
  at,
  null,
  null,
  null,
  null,
  gps ? 40 + at / 1000 : null,
  gps ? -3 : null,
  null,
]
/** Readings at 0, 1, 2 and, after a gap, at 9 and 10. */
const data = { rows: [sample(0), sample(1, false), sample(2), sample(9), sample(10)], cuts: [3] } as Data

describe('a flight with holes', () => {
  it('breaks the chart line at each gap', () => {
    expect(series(data, 1).map((point) => point[1])).toEqual([0, 1, 2, null, 9, 10])
  })
  it('breaks the path at a gap and where there is no position', () => {
    expect(pieces(data).map((piece) => piece.map((point) => point[2]))).toEqual([[0], [2], [9, 10]])
  })
  it('never draws the thread across a gap', () => {
    expect(threadPath([1, 2, null, 3, 4], 4).line.match(/M/g)).toHaveLength(2)
  })
})

it('finds a flight by its date or name, without accents, within the filter', () => {
  const row = (name: string | null, video: boolean) =>
    ({ name, video, source: 'DJI Neo', when: 1_797_578_400 }) as Row
  const rows = [row('Estación.csv', true), row(null, false)]
  expect(matching(rows, 'all', 'estacion')).toHaveLength(1)
  expect(matching(rows, 'all', '2026 neo')).toHaveLength(2)
  expect(matching(rows, 'video', '2026')).toHaveLength(1)
  expect(matching(rows, 'gps', '')).toHaveLength(0)
})
