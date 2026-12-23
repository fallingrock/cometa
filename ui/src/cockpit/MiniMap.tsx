import { slice } from '../bridge/client'
import type { Around, MiniMap as Chart } from '../bridge/types'
import { Icon } from '../kit/Icon'
import { TEXT } from '../kit/layout'
import { MarkShape } from '../kit/marks'
import { cx } from '../lib/format'
import { t } from '../lib/t'

/** The box the core draws for. */
const W = 176
const H = 132

function Wind({ wind }: { wind: NonNullable<Around['wind']> }) {
  return (
    <span class={cx('flex items-center gap-1 whitespace-nowrap', wind.tone !== 'ok' && TEXT[wind.tone])}>
      {wind.from != null && (
        // The arrow points where the wind goes, as it pushes the aircraft.
        <span style={{ transform: `rotate(${wind.from + 180}deg)` }} class="flex">
          <Icon name="navigation-2" size={13} />
        </span>
      )}
      <span class="sr-only">{t('Viento')}</span>
      {wind.text}
    </span>
  )
}

/** Where the aircraft is, and what the air around it is like. The core chooses the ground; the page draws the marks. */
export function MiniMap() {
  // With the map in the place of the picture, only what is said about the air.
  const map = slice('picture').value.map ? null : slice('mini').value
  const { wind, zone } = slice('around').value
  if (!map && !wind && !zone) return null
  // Without signal, how old this is matters more than the airspace.
  const line = map?.lost ? { text: map.lost, tone: 'warn' as const } : zone
  return (
    <figure
      aria-label={t('Mapa')}
      class={cx('cut edge bg-plate', map ? 'h-33 w-44 compact:h-30 compact:w-40' : 'w-max max-w-60')}
    >
      {map && <Ground map={map} />}
      {line && (
        <p
          class={cx(
            'relative text-balance bg-night px-1.5 font-semibold text-xs',
            map ? 'w-max max-w-[calc(100%-20px)] pl-2.5' : 'py-1.5',
            line.tone === 'ok' ? 'text-paper-2' : TEXT[line.tone],
          )}
        >
          {line.text}
        </p>
      )}
      {wind && (
        <p
          class={cx(
            'bg-night pr-2.5 pl-1.5 font-medium text-xs',
            map ? 'absolute right-0 bottom-0' : 'relative py-1.5',
          )}
        >
          <Wind wind={wind} />
        </p>
      )}
    </figure>
  )
}

const line = (points: [number, number][]) => points.map(([x, y]) => `${x * W},${y * H}`).join(' ')

export function Ground({ map }: { map: Chart }) {
  const { ground, marks } = map
  const pilot = marks.find((mark) => mark.kind === 'pilot')
  const drone = marks.find((mark) => mark.kind === 'drone' || mark.kind === 'last')
  return (
    <>
      {ground && (
        <img
          src={ground.src}
          alt=""
          class="absolute max-w-none brightness-[.82] saturate-[.85]"
          style={{
            left: `${ground.x * 100}%`,
            top: `${ground.y * 100}%`,
            width: `${ground.w * 100}%`,
            height: `${ground.h * 100}%`,
          }}
        />
      )}
      <svg class="absolute inset-0 h-full w-full" viewBox={`0 0 ${W} ${H}`} aria-hidden="true">
        {map.route.length > 1 && (
          <polyline
            points={line(map.route)}
            fill="none"
            stroke="var(--color-paper)"
            stroke-width="1.5"
            stroke-dasharray="4 3"
          />
        )}
        {map.trail.length > 1 && (
          <polyline points={line(map.trail)} fill="none" stroke="var(--color-flare)" stroke-width="2.5" />
        )}
        {pilot && drone && (
          <polyline
            points={line([
              [pilot.x, pilot.y],
              [drone.x, drone.y],
            ])}
            stroke="var(--color-ice)"
            stroke-width="1"
          />
        )}
        {marks.map((mark) => (
          <Mark key={`${mark.kind}${mark.x}${mark.y}`} mark={mark} drone={drone} />
        ))}
      </svg>
      <span class="absolute top-0 right-0 bg-night px-1.5 font-semibold text-xs">{t('N')}</span>
      {map.scale && (
        <span class="absolute bottom-1.5 left-2 w-3/16 whitespace-nowrap border-paper border-b-2 text-xs [text-shadow:0_0_3px_#000,0_0_3px_#000]">
          {map.scale}
        </span>
      )}
      {map.note && (
        <p class="absolute inset-x-3 top-1/2 -translate-y-1/2 text-center text-paper-2 text-xs">{map.note}</p>
      )}
    </>
  )
}

type Spot = Chart['marks'][number]

function Mark({ mark: { kind, x, y, turn, label, stale }, drone }: { mark: Spot; drone?: Spot }) {
  // The drone is drawn last: beside it, the label goes over or under its row.
  const below = drone ? (y - drone.y) * H : H
  return (
    <g transform={`translate(${x * W} ${y * H})`} opacity={stale ? 0.55 : 1}>
      <g transform={`rotate(${turn ?? 0})`}>
        <MarkShape kind={kind} />
      </g>
      {label && (
        // On the side where it fits.
        <text
          x={x > 0.5 ? -9 : 9}
          y={Math.abs(below) > 16 ? 4 : below < 0 ? -12 : 20}
          text-anchor={x > 0.5 ? 'end' : 'start'}
          // The drawing shrinks with a small window; its words do not.
          class="fill-paper text-xs compact:text-sm"
          stroke="#000"
          stroke-width="3"
          paint-order="stroke"
        >
          {label}
        </text>
      )}
    </g>
  )
}
