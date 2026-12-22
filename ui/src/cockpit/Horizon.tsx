import { useComputed } from '@preact/signals'
import { slice } from '../bridge/client'

/** Pixels per degree of pitch. */
const PX = 5.4
const LINES = 'M-170 0H-60M60 0H170'
const PAIRS = [-40, -30, -20, -10, 10, 20, 30, 40].map((d) => `M-80 ${-d * PX}h46M34 ${-d * PX}h46`).join('')
const AIRCRAFT = 'M-36 0h18L0 14 18 0h18'

/** Attitude over the picture. Two strokes, so that it reads on snow and on night. */
export function Horizon() {
  const motion = slice('motion')
  const known = useComputed(() => motion.value.roll != null && motion.value.pitch != null)
  const turn = useComputed(() => {
    const { roll, pitch } = motion.value
    return `rotate(${-(roll ?? 0)}) translate(0 ${(pitch ?? 0) * PX})`
  })
  if (!known.value) return null
  return (
    <svg
      class="pointer-events-none absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 compact:scale-80"
      width="360"
      height="300"
      viewBox="-180 -150 360 300"
      fill="none"
      aria-hidden="true"
    >
      <clipPath id="ladder">
        <rect x="-180" y="-120" width="360" height="240" />
      </clipPath>
      <g clip-path="url(#ladder)">
        <g transform={turn}>
          <path d={LINES + PAIRS} stroke="#000" stroke-opacity=".45" stroke-width="4" />
          <path d={LINES} stroke="#fff" stroke-width="1.75" />
          <path d={PAIRS} stroke="#fff" stroke-width="1.75" opacity=".8" />
        </g>
      </g>
      <path d={AIRCRAFT} stroke="#000" stroke-opacity=".45" stroke-width="5" />
      <path d={AIRCRAFT} stroke="var(--color-flare)" stroke-width="2.5" />
    </svg>
  )
}
