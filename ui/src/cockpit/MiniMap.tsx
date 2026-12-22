import { slice } from '../bridge/client'
import type { Around, MiniMap as Chart } from '../bridge/types'
import { Icon } from '../kit/Icon'
import { TEXT } from '../kit/layout'
import { cx } from '../lib/format'
import { t } from '../lib/t'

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

/** Where the aircraft is, and what the air around it is like. The core draws the ground; the page, the marks. */
export function MiniMap({ class: cls }: { class?: string }) {
  const map = slice('mini').value
  const { wind, zone } = slice('around').value
  if (!map && !wind && !zone) return null
  return (
    <figure
      aria-label={t('Mapa')}
      class={cx('cut edge absolute w-44 bg-plate compact:w-36', map && 'h-33 compact:h-27', cls)}
    >
      {map && <Ground map={map} />}
      {zone && (
        <p
          title={zone.text}
          class={cx(
            'relative max-w-[calc(100%-20px)] truncate bg-night px-1.5 font-semibold text-xs',
            map ? 'w-max' : 'max-w-full py-1.5',
            zone.tone === 'ok' ? 'text-paper-2' : TEXT[zone.tone],
          )}
        >
          {zone.text}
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

function Ground({ map }: { map: Chart }) {
  return (
    <>
      {map.src && (
        <img
          src={map.src}
          alt=""
          class="absolute inset-0 h-full w-full object-cover brightness-[.82] saturate-[.85]"
        />
      )}
      <svg class="absolute inset-0 h-full w-full" viewBox="0 0 176 132" aria-hidden="true">
        {map.trail.length > 1 && (
          <polyline
            points={map.trail.map(([x, y]) => `${x * 176},${y * 132}`).join(' ')}
            fill="none"
            stroke="var(--color-flare)"
            stroke-width="2.5"
          />
        )}
        {map.marks.map((mark) => {
          const place = `translate(${mark.x * 176} ${mark.y * 132})`
          if (mark.kind === 'drone' || mark.kind === 'traffic')
            return (
              <path
                key={mark.kind + mark.label}
                d="M0-10 7 7 0 3-7 7z"
                transform={`${place} rotate(${mark.turn ?? 0})`}
                fill={mark.kind === 'drone' ? 'var(--color-paper)' : 'var(--color-amber)'}
                stroke="#000"
                stroke-width="1.2"
                opacity={mark.stale ? 0.5 : 1}
              />
            )
          return (
            <g key={mark.kind} transform={place} opacity={mark.stale ? 0.5 : 1}>
              {mark.kind === 'last' ? (
                <path d="M-5-5 5 5M5-5-5 5" stroke="var(--color-paper)" stroke-width="2.5" />
              ) : (
                <circle
                  r={mark.kind === 'home' ? 4.5 : 3.5}
                  fill={mark.kind === 'home' ? 'var(--color-paper)' : 'var(--color-ice)'}
                  stroke="#000"
                  stroke-width="1.5"
                />
              )}
            </g>
          )
        })}
      </svg>
      <span class="absolute top-0 right-0 bg-night px-1.5 font-semibold text-xs">{t('N')}</span>
      {map.scale && <span class="absolute bottom-0 left-0 bg-night px-1.5 text-xs">{map.scale}</span>}
      {map.note && (
        <p class="absolute inset-x-3 top-1/2 -translate-y-1/2 text-center text-paper-2 text-xs">{map.note}</p>
      )}
    </>
  )
}
