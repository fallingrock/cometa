import type { ComponentChildren } from 'preact'
import { useEffect, useRef, useState } from 'preact/hooks'
import { cx } from '../lib/format'

/** The look of a row that opens something: a flight, a model, a section. */
export const item = (here: boolean) =>
  cx(
    'relative flex w-full items-center gap-4 border-line border-b px-5 text-left transition-colors',
    here
      ? 'bg-plate-3 before:absolute before:inset-y-0 before:left-0 before:w-0.75 before:bg-flare'
      : 'hover:bg-plate-2',
  )

/** Rows drawn beyond what is seen, so that the focus can go on to the next one. */
const SPARE = 6

/** Which rows of the same height are in sight. */
export function inSight(top: number, room: number, height: number, count: number): [number, number] {
  const from = Math.floor(top / height) - SPARE
  const to = Math.ceil((top + room) / height) + SPARE
  return [Math.min(count, Math.max(0, from)), Math.min(count, Math.max(0, to))]
}

/** A list of thousands that only draws the rows in sight. All of them are as high as `height`. */
export function Rows<T>({
  items,
  height,
  label,
  at,
  class: cls,
  children,
}: {
  items: T[]
  height: number
  label: string
  /** The row that has to be in sight when the list opens and whenever this changes. */
  at?: number
  class?: string
  children: (item: T, index: number) => ComponentChildren
}) {
  const box = useRef<HTMLDivElement>(null)
  const [{ top, room }, setSeen] = useState({ top: (at ?? 0) * height, room: 900 })
  useEffect(() => {
    const el = box.current
    if (!el) return
    const look = () => setSeen({ top: el.scrollTop, room: el.clientHeight })
    const size = new ResizeObserver(look)
    size.observe(el)
    el.addEventListener('scroll', look, { passive: true })
    return () => {
      size.disconnect()
      el.removeEventListener('scroll', look)
    }
  }, [])
  useEffect(() => {
    const el = box.current
    if (!el || at == null) return
    const [start, end] = [at * height, (at + 1) * height]
    if (start < el.scrollTop) el.scrollTop = start
    else if (end > el.scrollTop + el.clientHeight) el.scrollTop = end - el.clientHeight
  }, [at, height])
  const [from, to] = inSight(top, room, height, items.length)
  return (
    <div ref={box} class={cx('overflow-y-auto', cls)}>
      <ul aria-label={label} class="relative" style={{ height: `${items.length * height}px` }}>
        {items.slice(from, to).map((one, i) => (
          <li
            // biome-ignore lint/suspicious/noArrayIndexKey: its place is what a row keeps while it scrolls
            key={from + i}
            aria-setsize={items.length}
            aria-posinset={from + i + 1}
            class="absolute inset-x-0 flex"
            style={{ top: `${(from + i) * height}px`, height: `${height}px` }}
          >
            {children(one, from + i)}
          </li>
        ))}
      </ul>
    </div>
  )
}

/** Work that takes a while, on the thread. Without a `value`, nobody knows how much is left. */
export function Progress({
  label,
  detail,
  value,
}: {
  label: string
  detail?: string
  /** 0…1 */
  value: number | null
}) {
  const done = Math.min(1, Math.max(0, value ?? 0)) * 100
  return (
    <div class="grid gap-2.5 py-1">
      <p class="flex items-baseline justify-between gap-4 text-sm">
        <span class="min-w-0 truncate font-medium">{label}</span>
        <span class="shrink-0 text-paper-2 tabular-nums">{detail}</span>
      </p>
      <div
        role="progressbar"
        aria-label={label}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={value == null ? undefined : Math.round(done)}
        aria-valuetext={detail}
        class="relative h-2"
      >
        <span class="absolute inset-x-0 top-0.75 h-0.5 bg-line-2" />
        <span class="absolute top-0.75 left-0 h-0.5 bg-flare" style={{ width: `${done}%` }} />
        {value != null && (
          <span
            class="absolute top-0 size-2 rotate-45 bg-flare"
            style={{ left: `calc(${done}% - ${done / 100} * 8px)` }}
          />
        )}
      </div>
    </div>
  )
}
