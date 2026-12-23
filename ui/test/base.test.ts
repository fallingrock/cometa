import { afterEach, describe, expect, it, vi } from 'vitest'
import { threadPath } from '../src/kit/Thread'
import { clock, daySaved, figure, meters, NONE } from '../src/lib/format'
import { lang, t } from '../src/lib/t'

afterEach(() => {
  lang.value = 'es'
  vi.unstubAllEnvs()
})

describe('figures', () => {
  it('never turns a missing reading into a zero', () => {
    for (const nothing of [null, undefined, Number.NaN, Number.POSITIVE_INFINITY])
      expect([figure(nothing), clock(nothing), meters(nothing)]).toEqual([NONE, NONE, NONE])
  })
  it('writes signs and decimals like the reader does', () => {
    expect(figure(-15.26, 1)).toBe('−15,3')
    expect(figure(-0.04, 1)).toBe('0,0')
    expect(figure(0.4, 1, true)).toBe('+0,4')
    expect(figure(0.001, 1, true)).toBe('0,0')
    lang.value = 'en'
    expect(figure(1.5, 1)).toBe('1.5')
  })
  it('counts time past the hour', () => {
    expect([clock(134), clock(3734), clock(-3)]).toEqual(['02:14', '1:02:14', '00:00'])
  })
  it('keeps the day of a date without an hour on both sides of Greenwich', () => {
    for (const zone of ['America/Bogota', 'Europe/Madrid', 'Pacific/Auckland']) {
      vi.stubEnv('TZ', zone)
      expect(daySaved('2026-12-01T00:00:00Z', 'short')).toBe('1 dic 2026')
    }
    expect([daySaved(''), daySaved(null)]).toEqual([NONE, NONE])
  })
})

it('keeps the Spanish text when there is no translation, with its figures in order', () => {
  expect(t('Batería al ~ %, ~ satélites', 18, 14)).toBe('Batería al 18 %, 14 satélites')
})

describe('the thread', () => {
  it('is a flat line before the first metre', () => {
    expect(threadPath([], 30).line).toBe('M0 40H1275')
  })
  it('keeps heights beyond its scale inside the drawing', () => {
    const { at } = threadPath([-5, 10, 90], 30)
    expect([at(0), at(1)]).toEqual([40, 4])
  })
})
