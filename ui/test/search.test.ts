import { describe, expect, it } from 'vitest'
import { ENTRIES } from '../src/settings/find'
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
