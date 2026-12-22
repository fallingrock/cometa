import { Marker } from 'maplibre-gl'
import { type ComponentChildren, render } from 'preact'
import { useEffect, useRef, useState } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import type { Spot } from '../bridge/types'
import { MarkShape } from '../kit/marks'
import { type Place, useMap } from './MapView'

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

/** The aircraft, the pilot, the take-off point… with the drawing of the minimap. */
export function Mark({ at, kind, turn, label, stale }: Partial<Spot> & Pick<Spot, 'kind'> & { at: Place }) {
  return (
    <Pin at={at} front={kind === 'drone'}>
      <div class="pointer-events-none flex items-center" style={{ opacity: stale ? 0.55 : 1 }}>
        <svg width="28" height="28" viewBox="-14 -14 28 28" class="overflow-visible" aria-hidden="true">
          <g style={{ transform: `rotate(calc(${turn ?? 0}deg - var(--bearing, 0) * 1deg))` }}>
            <MarkShape kind={kind} />
          </g>
        </svg>
        {label && (
          <span class="on-video absolute left-full whitespace-nowrap font-semibold text-sm">{label}</span>
        )}
      </div>
    </Pin>
  )
}

/** Everyone who is out there right now: aircraft, pilot, take-off point and traffic. */
export function Everyone() {
  const spots = useSlice('spots')
  return (
    <>
      {spots?.marks.map((mark, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: any marker can take any place
        <Mark key={i} {...mark} />
      ))}
    </>
  )
}
