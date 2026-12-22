import { useState } from 'preact/hooks'
import { Chart, type Point } from '../kit/Chart'
import { Segmented } from '../kit/controls'
import { meters } from '../lib/format'
import { MapTools, MapView, type Place } from '../map/MapView'
import { Mark } from '../map/Pin'
import { around, curtain, route, together } from '../map/route'
import type { Base } from '../map/style'

const HOME: Place = [-3.63916, 40.62365]
const TRACK: Place[] = [HOME, [-3.6386, 40.6242], [-3.6371, 40.6249], [-3.6358, 40.6243], [-3.6352, 40.6231]]
const PLAN = route('plan', [HOME, [-3.6412, 40.6251], [-3.6389, 40.6262]], '#f7f6f2', true)
const FLAT = together(PLAN, route('track', TRACK))
/** The same flight with its heights, in short pieces as the telemetry has them. */
const FLIGHT = TRACK.slice(1).flatMap((to, i) => {
  const from = TRACK[i] as Place
  return Array.from({ length: 20 }, (_, step): [number, number, number] => {
    const at = step / 20
    const height = 22 + 14 * Math.sin((i + at) * 1.6) - (i + at < 0.4 ? 30 * (0.4 - i - at) : 0)
    return [from[0] + (to[0] - from[0]) * at, from[1] + (to[1] - from[1]) * at, height]
  })
})
const RAISED = together(PLAN, curtain('track', FLIGHT))

const HEIGHTS = Array.from({ length: 600 }, (_, i): Point => {
  if (i > 380 && i < 420) return [i, null]
  return [i, i < 20 ? i : 22 + 9 * Math.sin(i / 70) + Math.sin(i / 5)]
})
const BATTERY = Array.from({ length: 60 }, (_, i): Point => [i * 10, 96 - i * 0.9])
const GROUND = Array.from(
  { length: 120 },
  (_, i): Point => [i * 12, 640 + 40 * Math.sin(i / 18) + 6 * Math.sin(i / 4)],
)
const PATH = GROUND.map(([x, y]): Point => [x, (y ?? 0) + 45 - 30 * Math.sin(x / 520) ** 2])

function Charts() {
  const [cursor, setCursor] = useState(214)
  return (
    <div class="grid content-start gap-8 overflow-y-auto p-8">
      <Chart
        label="Altura"
        unit="m"
        digits={1}
        class="h-56"
        lines={[{ name: 'Altura', points: HEIGHTS, ink: 'flare', area: true }]}
        limits={[{ at: 40, name: 'Techo' }]}
        from={0}
        to={600}
        floor={0}
        cursor={cursor}
        onCursor={setCursor}
      />
      <Chart
        label="Batería"
        unit="%"
        class="h-40"
        lines={[{ name: 'Batería', points: BATTERY }]}
        limits={[{ at: 20, name: 'Aterriza' }]}
        from={0}
        to={600}
        floor={0}
        ceiling={100}
        cursor={cursor}
        onCursor={setCursor}
      />
      <Chart
        label="Perfil del terreno"
        unit="m"
        class="h-48"
        lines={[
          { name: 'Terreno', points: GROUND, ink: 'muted', area: true },
          { name: 'Ruta', points: PATH, ink: 'flare' },
        ]}
        from={0}
        to={1428}
        along={meters}
      />
    </div>
  )
}

/** Every shared piece on one screen: `?mock=…&page=kit`. It never reaches the app. */
export default function KitPage() {
  const [base, setBase] = useState<Base>('streets')
  const [relief, setRelief] = useState('yes')
  if (new URLSearchParams(location.search).get('at') === 'charts')
    return (
      <main class="h-full overflow-y-auto">
        <Charts />
      </main>
    )
  return (
    <main class="relative h-full">
      <MapView
        label="Mapa de prueba"
        look={{ base, relief: relief !== 'no', raised: relief === '3d' }}
        over={relief === '3d' ? RAISED : FLAT}
        start={{ bounds: around(TRACK) }}
      >
        <Mark at={HOME} kind="home" />
        <Mark at={[-3.6352, 40.6231]} kind="drone" turn={130} label="20,6 m" />
        <Mark at={[-3.6401, 40.6229]} kind="pilot" label="Tú" />
        <MapTools />
        <div class="absolute top-4 left-4 flex gap-2">
          <Segmented
            label="Fondo"
            value={base}
            options={[
              { value: 'streets', label: 'Mapa' },
              { value: 'aerial', label: 'Foto aérea' },
              { value: 'topo', label: 'Topográfico' },
            ]}
            onChange={setBase}
          />
          <Segmented
            label="Relieve"
            value={relief}
            options={[
              { value: 'no', label: 'Plano' },
              { value: 'yes', label: 'Relieve' },
              { value: '3d', label: '3D' },
            ]}
            onChange={setRelief}
          />
        </div>
      </MapView>
    </main>
  )
}
