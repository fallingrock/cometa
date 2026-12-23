import { describe, expect, it, vi } from 'vitest'
import type { Basemap } from '../src/bridge/types'
import { route } from '../src/map/route'
import { freshData, mapStyle } from '../src/map/style'

vi.stubGlobal('document', { baseURI: 'http://localhost/' })
const has = { revision: 1, heights: { deepest: 12, bounds: [0, 40, 2, 42] } } as unknown as Basemap
const drawn = (places: [number, number][], color?: string) =>
  mapStyle(has, { base: 'streets' }, 'es', route('trail', places, color))

describe('what is new on the map', () => {
  it('is only the trail while the drone moves', () => {
    const next = drawn([
      [1, 41],
      [1, 41.1],
      [1, 41.2],
    ])
    const fresh = freshData(
      drawn([
        [1, 41],
        [1, 41.1],
      ]),
      next,
    )
    expect(fresh?.map(({ id }) => id)).toEqual(['trail'])
    expect(fresh?.[0]?.data).toBe((next.sources.trail as { data: unknown }).data)
  })

  it('is the whole style when a colour, a layer or a source changes', () => {
    const before = drawn([
      [1, 41],
      [1, 41.1],
    ])
    expect(
      freshData(
        before,
        drawn(
          [
            [1, 41],
            [1, 41.1],
          ],
          '#fff',
        ),
      ),
    ).toBeUndefined()
    expect(freshData(before, mapStyle(has, { base: 'streets' }, 'es'))).toBeUndefined()
    expect(
      freshData(
        before,
        mapStyle(
          { ...has, revision: 2 },
          { base: 'streets' },
          'es',
          route('trail', [
            [1, 41],
            [1, 41.1],
          ]),
        ),
      ),
    ).toBeUndefined()
  })
})
