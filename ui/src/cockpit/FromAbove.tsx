import { useEffect, useState } from 'preact/hooks'
import { useSlice } from '../bridge/client'
import type { Spots } from '../bridge/types'
import { Button } from '../kit/controls'
import { t } from '../lib/t'
import { MapTools, MapView, useMap } from '../map/MapView'
import { Everyone, Face, useTrail } from '../map/Pin'
import { look } from '../maps/mode'

/** How close the pilot left it. */
let zoom = 17

/**
 * The aircraft stays in the middle and the ground moves under it, until the
 * pilot drags the map to look somewhere else.
 */
function Aircraft({ drone, bare }: { drone: Spots['marks'][number]; bare: boolean }) {
  const map = useMap()
  const [held, setHeld] = useState(true)
  const [lon, lat] = drone.at
  useEffect(() => {
    // The arrows fly the aircraft.
    map.keyboard.disable()
    const letGo = () => setHeld(false)
    map.on('dragstart', letGo)
    return () => {
      map.off('dragstart', letGo)
      zoom = map.getZoom()
    }
  }, [map])
  useEffect(() => {
    // Without the button to come back, the map does not leave the aircraft.
    if (bare) {
      map.dragPan.disable()
      setHeld(true)
    } else map.dragPan.enable()
  }, [map, bare])
  useEffect(() => {
    const around = held ? ({ around: 'center' } as const) : undefined
    map.scrollZoom.enable(around)
    map.touchZoomRotate.enable(around)
  }, [map, held])
  useEffect(() => {
    // A new order would cut the zoom that the pilot is doing.
    if (held && !map.isZooming())
      map.easeTo({ center: [lon, lat], duration: 200, easing: (share) => share, essential: true })
  }, [map, held, lon, lat])
  return (
    <>
      <Everyone but={held ? drone : undefined} />
      {held && (
        <div class="pointer-events-none absolute inset-0 z-3 flex items-center justify-center">
          <Face {...drone} />
        </div>
      )}
      {!bare && (
        <MapTools class="right-3 bottom-18 flex-row! compact:bottom-16 tight:right-28">
          <Button
            icon="locate-fixed"
            label={t('Centrar en el dron')}
            pressed={held}
            onClick={() => setHeld(!held)}
          />
        </MapTools>
      )}
    </>
  )
}

/** What a link without a camera can show: the ground under the aircraft, as in Maps. */
export default function FromAbove({ bare }: { bare: boolean }) {
  const spots = useSlice('spots')
  const drone = spots?.marks.find(({ kind }) => kind === 'drone' || kind === 'last')
  const trail = useTrail()
  if (!drone) return null
  return (
    <MapView
      label={t('Mapa')}
      look={look.value}
      over={trail}
      start={{ center: drone.at, zoom }}
      // The thread hides the edge of the map, and the viewer has its figures there.
      class={bare ? '[--scale:none]' : '[--legend:34px] compact:[--legend:26px]'}
    >
      <Aircraft drone={drone} bare={bare} />
    </MapView>
  )
}
