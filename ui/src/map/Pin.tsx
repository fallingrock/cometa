import { Marker } from 'maplibre-gl'
import { type ComponentChildren, render } from 'preact'
import { useEffect, useMemo, useRef, useState } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import type { Spot } from '../bridge/types'
import { MarkShape } from '../kit/marks'
import { moment } from '../lib/format'
import { t } from '../lib/t'
import { type Place, useMap } from './MapView'
import { route } from './route'
import type { Over } from './style'

/**
 * Something with its own drawing at one place of the map. It always faces the
 * reader; what has a heading turns with `--bearing`, which the map keeps.
 */
export function Pin({
  at,
  children,
  onMove,
  front,
}: {
  at: Place
  children: ComponentChildren
  /** It can be dragged: where it was left. */
  onMove?: (at: Place) => void
  /** Over its neighbours. */
  front?: boolean
}) {
  const map = useMap()
  const [marker] = useState(() => new Marker({ element: document.createElement('div') }))
  const moved = useRef(onMove)
  moved.current = onMove
  const [lon, lat] = at
  useEffect(() => {
    marker.setLngLat([lon, lat])
  }, [marker, lon, lat])
  const loose = !!onMove
  useEffect(() => {
    marker.setDraggable(loose)
  }, [marker, loose])
  useEffect(() => {
    marker.getElement().style.zIndex = front ? '2' : '1'
  }, [marker, front])
  useEffect(() => {
    const drop = () => {
      const { lng, lat } = marker.getLngLat()
      moved.current?.([lng, lat])
    }
    marker.on('dragend', drop)
    marker.addTo(map)
    return () => {
      marker.off('dragend', drop)
      marker.remove()
      render(null, marker.getElement())
    }
  }, [marker, map])
  useEffect(() => render(children, marker.getElement()))
  return null
}

type Look = Partial<Spot> & Pick<Spot, 'kind'>

/** The drawing of the minimap. It turns with the map. */
export function Face({ kind, turn, label, stale, when }: Look) {
  const says = when ? t('Visto por última vez: ~', moment(when)) : label
  return (
    <div class="pointer-events-none relative flex items-center" style={{ opacity: stale ? 0.55 : 1 }}>
      <svg width="28" height="28" viewBox="-14 -14 28 28" class="overflow-visible" aria-hidden="true">
        <g style={{ transform: `rotate(calc(${turn ?? 0}deg - var(--bearing, 0) * 1deg))` }}>
          <MarkShape kind={kind} />
        </g>
      </svg>
      {says && (
        <span class="on-video absolute left-full whitespace-nowrap font-semibold text-sm">{says}</span>
      )}
    </div>
  )
}

/** The aircraft, the pilot, the take-off point… */
export function Mark({ at, ...look }: Look & { at: Place }) {
  return (
    <Pin at={at} front={look.kind === 'drone'}>
      <Face {...look} />
    </Pin>
  )
}

/** This flight so far. */
export function useTrail(color?: string): Over | undefined {
  const trail = useSlice('spots')?.trail
  return useMemo(() => (trail && trail.length > 1 ? route('trail', trail, color) : undefined), [trail, color])
}

/** Everyone who is out there right now: aircraft, pilot, take-off point and traffic. */
export function Everyone({ but }: { /** Drawn somewhere else. */ but?: Spot }) {
  const spots = useSlice('spots')
  return (
    <>
      {spots?.marks.map(
        (mark, i) =>
          // biome-ignore lint/suspicious/noArrayIndexKey: any marker can take any place
          mark !== but && <Mark key={i} {...mark} />,
      )}
    </>
  )
}
