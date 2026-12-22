import { computed } from '@preact/signals'
import { route as line } from '../map/route'
import type { Over } from '../map/style'
import type { Mode } from './mode'
import Below from './plan/Below'
import OnMap from './plan/OnMap'
import { Panel } from './plan/Panel'
import { route } from './plan/state'

/** The thread of the route, with a dot at every point for when pins would not fit. */
const over = computed((): Over | undefined => {
  const places = route.value.points.map(([lon, lat]): [number, number] => [lon, lat])
  if (!places.length) return undefined
  const thread = line('plan-line', places)
  return {
    sources: {
      ...thread.sources,
      'plan-points': {
        type: 'geojson',
        data: {
          type: 'FeatureCollection',
          features: places.map((coordinates, i) => ({
            type: 'Feature',
            properties: { i },
            geometry: { type: 'Point', coordinates },
          })),
        },
      },
    },
    layers: [
      ...(thread.layers ?? []),
      {
        id: 'plan-dots',
        type: 'circle',
        source: 'plan-points',
        paint: {
          'circle-radius': 4,
          'circle-color': '#000',
          'circle-stroke-color': '#ff5a2a',
          'circle-stroke-width': 2,
        },
      },
    ],
  }
})

export default { Panel, OnMap, Below, over } satisfies Mode
