import { describe, expect, it } from 'vitest'
import type { Source } from '../src/bridge/types'
import { ENTRIES, shown } from '../src/settings/find'
import { search } from '../src/settings/search'

const found = (query: string, read = (text: string) => text) =>
  search(ENTRIES, query, read).map((entry) => entry.id)

describe('the search of Settings', () => {
  it('takes words in any order, without accents or capitals', () => {
    expect(found('DESPEGAR satelites')).toEqual(['gps_takeoff_min'])
    expect(found('geocerca radio')).toEqual(['geofence_dist_m'])
    expect(found('video fondo')).toContain('scene')
    expect(found('satélites vídeo')).toEqual([])
    expect(found('   ')).toEqual([])
  })
  it('looks in the language on screen too', () => {
    const english = (text: string) => (text === 'Idioma' ? 'Language' : text)
    expect(found('language', english)).toEqual(['language'])
  })
})

it('a row the link does not obey is not offered', () => {
  const offered = (source: Source, ownRates = false) =>
    ENTRIES.filter((entry) => shown(entry.id, source, ownRates)).map((entry) => entry.id)
  expect(offered('neo')).toHaveLength(ENTRIES.length)
  expect(offered('elrs')).not.toContain('geofence_alt_m')
  expect(offered('elrs')).toContain('batt_land_soc')
  expect(offered('mavlink', true)).not.toContain('gain')
  expect(offered('mavlink', true)).toContain('geofence_alt_m')
})
