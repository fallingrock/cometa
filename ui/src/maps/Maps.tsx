import { useSignalEffect } from '@preact/signals'
import { useEffect, useMemo, useState } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import { Button, Segmented } from '../kit/controls'
import { Page } from '../kit/layout'
import { t } from '../lib/t'
import { MapTools, MapView, type Place, useMap } from '../map/MapView'
import { Everyone, useTrail } from '../map/Pin'
import { together } from '../map/route'
import { Layers } from './Layers'
import { asked, look, type Mode, type ModeName, mode } from './mode'
import { Traffic, useZones } from './Sky'

const MODES: Record<ModeName, () => Promise<{ default: Mode }>> = {
  explore: () => import('./Explore'),
  download: () => import('./Download'),
  plan: () => import('./Plan'),
  compare: () => import('./Compare'),
  forest: () => import('./Forest'),
}

type Eye = { center: Place; zoom: number; bearing?: number; pitch?: number }
/** Where the camera was when the page closed. */
let left: Eye | undefined
/** Without a position or a map of the field: the Iberian Peninsula. */
const NOWHERE: [Place, Place] = [
  [-9.6, 35.9],
  [4.4, 43.9],
]

/** Moves the camera for the panels and remembers it for the next visit. */
function Camera() {
  const map = useMap()
  useSignalEffect(() => {
    const sight = asked.value
    if (!sight) return
    if ('bounds' in sight) map.fitBounds(sight.bounds, { padding: 56, maxZoom: 17 })
    else map.flyTo({ center: sight.center, zoom: sight.zoom ?? Math.max(map.getZoom(), 14) })
    asked.value = null
  })
  useEffect(
    () => () => {
      const { lng, lat } = map.getCenter()
      left = { center: [lng, lat], zoom: map.getZoom(), bearing: map.getBearing(), pitch: map.getPitch() }
    },
    [map],
  )
  return null
}

const within = ([lon, lat]: Place, [west, south, east, north]: [number, number, number, number]) =>
  lon >= west && lon <= east && lat >= south && lat <= north

function useStart(): Eye | { bounds: [Place, Place] } | undefined {
  const has = useSlice('basemap')
  const spots = useSlice('spots')
  const places = useSlice('maps')?.places
  if (left) return left
  if (!has || !spots || !places) return undefined
  const someone = ['drone', 'pilot', 'home', 'last'].flatMap(
    (kind) => spots.marks.find((mark) => mark.kind === kind) ?? [],
  )[0]
  if (someone) return { center: someone.at, zoom: 15 }
  const field = has.aerial ?? has.topo ?? has.streets
  const town = places.find(({ id }) => id === 'pilot')?.at
  if (town && (!field || within(town, field.bounds))) return { center: town, zoom: 11 }
  if (!field) return { bounds: NOWHERE }
  const [west, south, east, north] = field.bounds
  return {
    bounds: [
      [west, south],
      [east, north],
    ],
  }
}

export default function MapsPage() {
  const [shown, setShown] = useState<{ name: ModeName; mode: Mode }>()
  useSignalEffect(() => {
    const name = mode.value
    let current = true
    MODES[name]().then((found) => current && setShown({ name, mode: found.default }))
    return () => {
      current = false
    }
  })
  const [open, setOpen] = useState(true)
  const start = useStart()
  const { Panel, OnMap, Below, Instead, over } = shown?.mode ?? {}
  const zones = useZones()
  const own = over?.value
  // On a plan, whose route is already Flare, what has been flown of it goes in white.
  const trail = useTrail(shown?.name === 'plan' ? '#f7f6f2' : undefined)
  // The same object while nothing changes, or the map redraws its style.
  const drawn = useMemo(
    () => together(...[zones, own, trail].filter((part) => part != null)),
    [zones, own, trail],
  )
  return (
    <Page
      title={t('Mapas')}
      bleed
      tools={
        <>
          <Segmented
            label={t('Qué hacer con el mapa')}
            value={mode.value}
            options={[
              { value: 'explore', label: t('Explorar') },
              { value: 'download', label: t('Descargar') },
              { value: 'plan', label: t('Planificar') },
              { value: 'compare', label: t('Comparar') },
              { value: 'forest', label: t('Bosque') },
            ]}
            onChange={(next) => {
              mode.value = next
            }}
            class="no-scrollbar min-w-0 overflow-x-auto tight:mr-auto tight:*:px-2!"
          />
          <Button
            icon="panel-right"
            class="[&>svg]:rotate-180"
            label={open ? t('Ocultar el panel') : t('Ver el panel')}
            pressed={open}
            onClick={() => setOpen(!open)}
          />
        </>
      }
    >
      <div class="flex h-full border-line border-t">
        {open && Panel && (
          <aside class="w-84 shrink-0 overflow-y-auto border-line border-r px-6 pb-6 compact:w-72 compact:px-4">
            <Panel key={shown?.name} />
          </aside>
        )}
        <div class="flex min-w-0 flex-1 flex-col">
          <div class="relative min-h-0 flex-1">
            {start &&
              (Instead ? (
                <Instead start={start}>
                  <Camera />
                  <Everyone />
                </Instead>
              ) : (
                <MapView label={t('Mapas')} look={look.value} over={drawn} start={start}>
                  <Camera />
                  <Everyone />
                  <Traffic />
                  <MapTools>
                    <Layers />
                  </MapTools>
                  {OnMap && <OnMap key={shown?.name} />}
                </MapView>
              ))}
          </div>
          {Below && <Below />}
        </div>
      </div>
    </Page>
  )
}
