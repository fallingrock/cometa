import type { ExpressionSpecification } from 'maplibre-gl'
import type { Place } from './MapView'
import type { Over } from './style'

/** A line that reads the same over a photo and over the dark map. */
export function route(id: string, places: Place[], color = '#ff5a2a', dashed = false): Over {
  const paint = { 'line-color': color, 'line-width': 3, ...(dashed && { 'line-dasharray': [2.5, 1.5] }) }
  const layout = { 'line-join': 'round', 'line-cap': dashed ? 'butt' : 'round' } as const
  return {
    sources: {
      [id]: {
        type: 'geojson',
        data: { type: 'Feature', properties: {}, geometry: { type: 'LineString', coordinates: places } },
      },
    },
    layers: [
      {
        id: `${id}-edge`,
        type: 'line',
        source: id,
        layout,
        paint: { 'line-color': '#000', 'line-width': 6, 'line-opacity': 0.55 },
      },
      { id, type: 'line', source: id, layout, paint },
    ],
  }
}

/**
 * A flight with its height: a curtain that hangs from the thread to the ground.
 * Only for a raised map. A place without height leaves a gap.
 */
export function curtain(id: string, flight: [...Place, number | null][], color = '#ff5a2a'): Over {
  // Half of its thickness, in degrees of latitude: 40 cm.
  const thin = 0.4 / 111_320
  const features = flight.slice(1).flatMap((to, i) => {
    const from = flight[i]
    if (from?.[2] == null || to[2] == null) return []
    const squeeze = Math.cos((to[1] * Math.PI) / 180)
    const [dx, dy] = [(to[0] - from[0]) * squeeze, to[1] - from[1]]
    const length = Math.hypot(dx, dy)
    if (!length) return []
    const [ox, oy] = [((-dy / length) * thin) / squeeze, (dx / length) * thin]
    const ring = [
      [from[0] + ox, from[1] + oy],
      [to[0] + ox, to[1] + oy],
      [to[0] - ox, to[1] - oy],
      [from[0] - ox, from[1] - oy],
      [from[0] + ox, from[1] + oy],
    ]
    const top = Math.max(0, (from[2] + to[2]) / 2)
    return [
      {
        type: 'Feature' as const,
        properties: { top },
        geometry: { type: 'Polygon' as const, coordinates: [ring] },
      },
    ]
  })
  const wall = (part: string, opacity: number, base: ExpressionSpecification | number) => ({
    id: `${id}-${part}`,
    type: 'fill-extrusion' as const,
    source: id,
    paint: {
      'fill-extrusion-color': color,
      'fill-extrusion-opacity': opacity,
      'fill-extrusion-height': ['get', 'top'] as ExpressionSpecification,
      'fill-extrusion-base': base,
      'fill-extrusion-vertical-gradient': false,
    },
  })
  return {
    sources: { [id]: { type: 'geojson', data: { type: 'FeatureCollection', features } } },
    layers: [wall('curtain', 0.28, 0), wall('thread', 1, ['max', 0, ['-', ['get', 'top'], 0.8]])],
  }
}

/** Several things on the same map, the first one below. */
export function together(...parts: Over[]): Over {
  return {
    sources: Object.assign({}, ...parts.map((part) => part.sources)),
    ground: parts.flatMap((part) => part.ground ?? []),
    layers: parts.flatMap((part) => part.layers ?? []),
  }
}

/** The box around some places, for `start` and `fitBounds`. */
export function around(places: Place[]): [Place, Place] {
  const lon = places.map((place) => place[0])
  const lat = places.map((place) => place[1])
  return [
    [Math.min(...lon), Math.min(...lat)],
    [Math.max(...lon), Math.max(...lat)],
  ]
}
