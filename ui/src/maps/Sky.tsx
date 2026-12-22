import { useMemo } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import { MarkShape } from '../kit/marks'
import { t } from '../lib/t'
import { Pin } from '../map/Pin'
import type { Over } from '../map/style'
import './types'

/** The colour and the line of each kind of zone, by its number in the core. */
export const KINDS = [
  { colour: '#ffb45c', dash: [4, 1.5] }, // needs authorisation
  { colour: '#9ccbff', dash: [1.5, 1.5] }, // conditional
  { colour: '#ff6b5e', dash: [1, 0] }, // prohibited
  { colour: '#c5c3bd', dash: [1.5, 1.5] }, // other
]

/** The official zones under the names of the places, or nothing when hidden. */
export function useZones(): Over | undefined {
  const url = useSlice('airspace')?.zones.overlay
  const shown = useSlice('settings')?.values
  const layers = shown?.enaire_show
    ? [shown.enaire_aero, shown.enaire_urbano, shown.enaire_infra].flatMap((on, i) => (on ? [i] : []))
    : []
  const which = layers.join()
  return useMemo(() => {
    if (!url || !which) return undefined
    const paint = [
      'match',
      ['get', 'k'],
      ...KINDS.slice(0, 3).flatMap((kind, i) => [i, kind.colour]),
      '#c5c3bd',
    ]
    const filter = ['in', ['get', 'l'], ['literal', which.split(',').map(Number)]]
    return {
      sources: { zones: { type: 'geojson', data: new URL(url, document.baseURI).href } },
      ground: [
        // A dozen zones overlap over a city. Only what is forbidden is filled; the
        // others show the inner side of their edge, as aeronautical charts do.
        {
          id: 'zones-fill',
          type: 'fill',
          source: 'zones',
          filter: ['all', filter, ['==', ['get', 'k'], 2]],
          paint: { 'fill-color': paint, 'fill-opacity': 0.1 },
        },
        {
          id: 'zones-edge',
          type: 'line',
          source: 'zones',
          filter,
          paint: { 'line-color': paint, 'line-width': 8, 'line-offset': 4, 'line-opacity': 0.14 },
        },
        ...KINDS.map((kind, i) => ({
          id: `zones-line-${i}`,
          type: 'line',
          source: 'zones',
          filter: ['all', filter, ['==', ['get', 'k'], i]],
          paint: { 'line-color': kind.colour, 'line-width': 1.5, 'line-dasharray': kind.dash },
        })),
      ],
    } as Over
  }, [url, which])
}

/** Other aircraft near, when the pilot asked for them. */
export function Traffic() {
  const traffic = useSlice('traffic')
  if (!traffic) return null
  const { seen, total } = traffic
  return (
    <>
      {seen.map((one) => (
        <Pin key={one.id} at={one.at}>
          <div class="pointer-events-none flex items-center" style={{ opacity: one.near ? 1 : 0.75 }}>
            <svg width="28" height="28" viewBox="-14 -14 28 28" class="overflow-visible" aria-hidden="true">
              <g style={{ transform: `rotate(calc(${one.turn ?? 0}deg - var(--bearing, 0) * 1deg))` }}>
                <MarkShape kind="traffic" />
              </g>
            </svg>
            <span class="on-video absolute left-full whitespace-nowrap text-amber text-xs">
              <b class="font-semibold">{one.name}</b> {one.height}
              {one.distance && ` · ${one.distance}`}
            </span>
          </div>
        </Pin>
      ))}
      <p
        role="status"
        class="cut cut-8 -translate-x-1/2 pointer-events-none absolute top-4 left-1/2 w-max max-w-[60%] bg-night/85 px-4 py-2 text-center text-sm"
      >
        {total > seen.length ? t('Se ven ~ de ~ aviones', seen.length, total) : t('Aviones cerca: ~', total)}
        <span class="block text-paper-2">{t('Informativo, no sustituye a mirar')}</span>
      </p>
    </>
  )
}
