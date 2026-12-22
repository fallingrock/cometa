import { useComputed } from '@preact/signals'
import { slice } from '../bridge/client'
import { Num } from '../kit/Num'
import { figure } from '../lib/format'
import { t } from '../lib/t'

const PX = 2.9
/** Enough tape on both sides for the widest instrument. */
const SIDE = 72

function letter(degrees: number): string | undefined {
  switch (degrees) {
    case 0:
      return t('N')
    case 45:
      return t('NE')
    case 90:
      return t('E')
    case 135:
      return t('SE')
    case 180:
      return t('S')
    case 225:
      return t('SO')
    case 270:
      return t('O')
    case 315:
      return t('NO')
  }
}

/** A bearing written in figures, wider than its mark. */
const numbered = (at: number) => at % 30 === 0 && !letter(at)

function Tape() {
  const marks = []
  for (let d = -SIDE + (SIDE % 5); d <= 360 + SIDE; d += 5) {
    const at = ((d % 360) + 360) % 360
    const x = d * PX
    const name = letter(at)
    if (name || numbered(at)) {
      marks.push(
        <text
          key={d}
          x={x}
          y={31}
          text-anchor="middle"
          class={name ? 'fill-paper font-semibold text-xs' : 'fill-paper-2 font-medium text-xs'}
        >
          {name ?? at}
        </text>,
      )
    } else if (![5, 355].some((step) => numbered((at + step) % 360))) {
      marks.push(<path key={d} d={`M${x} 23v${at % 10 ? 5 : 8}`} stroke="var(--color-paper-3)" />)
    }
  }
  return <>{marks}</>
}

/** Heading tape. The tape is drawn once and only slides. */
export function Heading() {
  const motion = slice('motion')
  const slide = useComputed(() => `translate(${-(motion.value.heading ?? 0) * PX} 0)`)
  const text = useComputed(() => {
    const heading = motion.value.heading
    return heading == null ? figure(null) : `${figure(((Math.round(heading) % 360) + 360) % 360)}°`
  })
  const known = useComputed(() => motion.value.heading != null)
  return (
    <div
      class="cut cut-8 edge h-13 w-98 shrink-0 bg-plate compact:w-60 tight:w-44 tight:max-[700px]:w-24"
      role="img"
      aria-label={`${t('Rumbo')} ${text}`}
    >
      {known.value && (
        <div class="tape absolute inset-0 overflow-hidden max-[700px]:hidden">
          <svg class="absolute top-0 left-1/2 h-full w-px overflow-visible" aria-hidden="true">
            <g transform={slide}>
              <Tape />
            </g>
          </svg>
        </div>
      )}
      <div class="absolute inset-0 flex items-center justify-center">
        <Num value={text.value} class="text-d2" />
      </div>
      <svg class="absolute bottom-0 left-1/2 -translate-x-1/2" width="10" height="9" aria-hidden="true">
        <path d="M5 0l5 9H0z" fill="var(--color-flare)" />
      </svg>
    </div>
  )
}
