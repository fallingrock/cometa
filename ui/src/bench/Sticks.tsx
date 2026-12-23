import { clamp } from '../lib/format'

/** Two sticks as they are held: each goes from −1 to 1, up and right positive. */
export function Sticks({
  left,
  right,
  names,
}: {
  left: [number, number]
  right: [number, number]
  /** Under each stick: what it moves. */
  names: [string, string]
}) {
  return (
    <div class="flex w-full justify-center gap-6 compact:gap-4">
      {[left, right].map(([x, y], i) => (
        <figure key={names[i]} class="grid w-full min-w-0 max-w-56 content-start gap-2 text-center">
          <span class="cut cut-16 edge relative block aspect-square bg-plate">
            <span class="absolute inset-x-3 top-1/2 h-px bg-line-2" />
            <span class="absolute inset-y-3 left-1/2 w-px bg-line-2" />
            <span
              class="absolute size-5 -translate-x-1/2 -translate-y-1/2 rotate-45 bg-paper"
              style={{ left: `${50 + clamp(x, -1, 1) * 40}%`, top: `${50 - clamp(y, -1, 1) * 40}%` }}
            />
          </span>
          <figcaption class="text-paper-2 text-sm">{names[i]}</figcaption>
        </figure>
      ))}
    </div>
  )
}
