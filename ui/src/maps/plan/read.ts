import { figure } from '../../lib/format'
import { t } from '../../lib/t'

/** «40.62, -3.64» or «40,62; -3,64»: latitude and longitude, or null. */
export function place(text: string): { lat: number; lon: number } | null {
  const found = /^\s*(-?\d+(?:[.,]\d+)?)\s*[,;\s]\s*(-?\d+(?:[.,]\d+)?)\s*$/.exec(text)
  if (!found) return null
  const [lat, lon] = found.slice(1).map((part) => Number(part.replace(',', '.'))) as [number, number]
  return Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? { lat, lon } : null
}

/** How long a route takes, roughly: it does not count take-off or wind. */
export function about(seconds: number): [string, string] {
  if (seconds < 60) return [figure(seconds), 's']
  const minutes = Math.round(seconds / 60)
  if (minutes < 60) return [figure(minutes), 'min']
  return [`${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}`, 'h']
}

/** Metres or kilometres, the figure apart from its unit. */
export function far(metres: number): [string, string] {
  return metres >= 1000 ? [figure(metres / 1000, 1), 'km'] : [figure(metres), 'm']
}

export const count = (points: number) => (points === 1 ? t('1 punto') : t('~ puntos', figure(points)))
