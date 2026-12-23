import { lang } from './t'

export const NONE = '—'

/** A figure for the pilot: decimal comma where it is used, a real minus, and never an invented zero. */
export function figure(value: number | null | undefined, digits = 0, plus = false): string {
  if (value == null || !Number.isFinite(value)) return NONE
  let text = value.toFixed(digits)
  if (Number(text) === 0) text = text.replace('-', '')
  if (plus && value > 0 && Number(text) !== 0) text = `+${text}`
  if (['es', 'de', 'fr', 'ca', 'ru'].includes(lang.value)) text = text.replace('.', ',')
  return text.replace('-', '−')
}

/** 02:14, or 1:02:14 past the hour. */
export function clock(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds)) return NONE
  const s = Math.max(0, Math.floor(seconds))
  const two = (n: number) => String(n).padStart(2, '0')
  const h = Math.floor(s / 3600)
  return h
    ? `${h}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`
    : `${two(Math.floor(s / 60))}:${two(s % 60)}`
}

export function meters(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return NONE
  return Math.abs(value) >= 1000 ? `${figure(value / 1000, 1)} km` : `${figure(value)} m`
}

export function bytes(value: number | null | undefined): string {
  if (value == null) return NONE
  const units = ['B', 'KB', 'MB', 'GB']
  let n = value
  let i = 0
  while (n >= 1000 && i < units.length - 1) {
    n /= 1000
    i++
  }
  return `${figure(n, i > 1 && n < 100 ? 1 : 0)} ${units[i]}`
}

export function day(epochSeconds: number, style: 'long' | 'short' = 'long'): string {
  return new Intl.DateTimeFormat(lang.value, {
    day: 'numeric',
    month: style,
    year: 'numeric',
  }).format(epochSeconds * 1000)
}

/** `2026-12-01…` as the pilot writes dates: that day, whatever the time zone. */
export function daySaved(stamp: string | null, style: 'long' | 'short' = 'long'): string {
  const at = Date.parse(`${stamp?.slice(0, 10)}T00:00`)
  return Number.isNaN(at) ? NONE : day(at / 1000, style)
}

function hour(epochSeconds: number): string {
  return new Intl.DateTimeFormat(lang.value, { hour: '2-digit', minute: '2-digit' }).format(
    epochSeconds * 1000,
  )
}

/** 23 dic 2026, 07:59 */
export const moment = (epochSeconds: number, style: 'long' | 'short' = 'short') =>
  `${day(epochSeconds, style)}, ${hour(epochSeconds)}`

export const clamp = (value: number, low: number, high: number) => Math.min(high, Math.max(low, value))
export const cx = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(' ')
