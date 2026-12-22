import { describe, expect, it } from 'vitest'
import css from '../src/app.css?raw'

const color = (name: string) => {
  const found = css.match(new RegExp(`--color-${name}: (#[0-9a-f]{6}|#[0-9a-f]{3});`))?.[1]
  if (!found) throw new Error(`no color ${name}`)
  const hex = found.length === 4 ? [...found.slice(1)].map((c) => c + c).join('') : found.slice(1)
  return [0, 2, 4].map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255)
}
const light = (name: string) => {
  const [r = 0, g = 0, b = 0] = color(name).map((c) =>
    c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4,
  )
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}
/** WCAG 2: 4.5 for text, 3 for large text, icons and edges that carry meaning. */
const contrast = (a: string, b: string) => {
  const [high = 0, low = 0] = [light(a), light(b)].sort((x, y) => y - x)
  return (high + 0.05) / (low + 0.05)
}

const SURFACES = ['night', 'plate', 'plate-2', 'plate-3']

describe('contrast', () => {
  it.each(['paper', 'paper-2', 'paper-3', 'flare-hi', 'mint', 'ice', 'amber', 'red'])(
    '%s reads on every surface',
    (ink) => {
      for (const surface of SURFACES)
        expect(contrast(ink, surface), `${ink} on ${surface}`).toBeGreaterThanOrEqual(4.5)
    },
  )
  it.each(['paper', 'paper-2', 'mint', 'ice', 'amber', 'red', 'flare'])('dark text reads on %s', (fill) => {
    expect(contrast('ink', fill)).toBeGreaterThanOrEqual(4.5)
  })
  it('light text reads on the solid red of danger', () => {
    expect(contrast('paper', 'red-solid')).toBeGreaterThanOrEqual(4.5)
    expect(contrast('paper', 'red-deep')).toBeGreaterThanOrEqual(4.5)
  })
  it('the thread stands out on every surface', () => {
    for (const surface of SURFACES) expect(contrast('flare', surface)).toBeGreaterThanOrEqual(3)
  })
})
