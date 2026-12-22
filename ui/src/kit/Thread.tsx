import type { Trace } from '../bridge/types'

/** A `null` height is a gap of a recorded flight: the thread stops and starts again. */
export type Drawn = Omit<Trace, 'heights'> & { heights: (number | null)[] }

const W = 1280
const H = 44
const BASE = 40
const LAST = W - 5
/** Where the thread ends, 0…1 of the width of its drawing. */
export const END = LAST / W

/**
 * The thread: height along the flight, drawn as one line. In the cockpit it is
 * the edge between the picture and the instruments; in a list, the portrait of
 * a flight; in the player, its time bar.
 */
export function threadPath(
  heights: (number | null)[],
  top: number,
): { line: string; at: (x: number) => number } {
  const y = (h: number) => BASE - Math.min(1, Math.max(0, h / Math.max(top, 1))) * (BASE - 4)
  const n = heights.length
  const across = (i: number) => ((i / Math.max(1, n - 1)) * LAST).toFixed(1)
  const line = n
    ? heights
        .map((h, i) => {
          if (h === null) return ''
          const starts = i === 0 || heights[i - 1] === null
          // A lonely reading is a dot: the round end of a line without length.
          const lonely = starts && heights[i + 1] == null && n > 1 ? 'h0.01' : ''
          return `${starts ? 'M' : 'L'}${across(i)} ${y(h).toFixed(1)}${lonely}`
        })
        .join('')
    : `M0 ${BASE}H${LAST}`
  return { line, at: (x) => (n ? y(heights[Math.round(x * (n - 1))] ?? 0) : BASE) }
}

export function Thread({ trace, solid, class: cls }: { trace: Drawn; solid?: string; class?: string }) {
  const { line, at } = threadPath(trace.heights, trace.top)
  /** A piece of the thread, a little below it. */
  const under = (from: number, to: number) => {
    const n = Math.max(2, Math.ceil((to - from) * (trace.heights.length - 1)) + 1)
    return Array.from({ length: n }, (_, i) => {
      const x = from + ((to - from) * i) / (n - 1)
      return `${i ? 'L' : 'M'}${(x * LAST).toFixed(1)} ${(at(x) + 5).toFixed(1)}`
    }).join('')
  }
  return (
    <svg class={cls} viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
      {solid && <path d={`${line}L${W} ${at(1)}V${H}H0Z`} fill={solid} />}
      {trace.takes.map(([from, to]) => (
        <path
          key={from}
          d={under(from, to)}
          fill="none"
          stroke="var(--color-red-solid)"
          stroke-width="3"
          vector-effect="non-scaling-stroke"
        />
      ))}
      <path
        d={line}
        fill="none"
        stroke="var(--color-flare)"
        stroke-width="2.5"
        stroke-linejoin="round"
        stroke-linecap="round"
        vector-effect="non-scaling-stroke"
      />
      {trace.photos.map((x) => (
        <path
          key={x}
          d={`M${x * LAST} ${at(x) - 5}v10`}
          stroke="var(--color-paper)"
          stroke-width="2"
          vector-effect="non-scaling-stroke"
        />
      ))}
    </svg>
  )
}
