import type { Draft, Moment, Pilot, Plan, Playhead, Review, Task } from '../autopilot/types'
import { setSlice } from '../bridge/client'
import type { Slices } from '../bridge/types'
import type { Place } from '../map/MapView'
import { has } from './words'

/**
 * Words: search, watch, drill, shape, draw, bad, blocked, offline, warning,
 * connected, nomodel, novideo, kept, review, refloss, playing.
 */

const HOME: Place = [-3.63916, 40.62365]
/** East and north of the clearing, in metres. */
const at = (e: number, n: number): Place => [HOME[0] + e / 84_500, HOME[1] + n / 111_320]
const grid = (x: number, y: number) => at(x - 4.5, y + 0.5)
const span = (length: number) => Array.from({ length }, (_, i) => i)
const circle = (e: number, n: number, r = 2.4) =>
  span(49).map((i) => at(e + r * Math.cos((i / 24) * Math.PI), n + r * Math.sin((i / 24) * Math.PI)))

const walk = (n: number) => at(-5 * (1 - Math.exp(-n / 12)) + 0.7 * Math.sin(n * 0.27), n)
const followed = span(55).map((i) => walk(8 + i))
const flown = span(55).map((i) => walk(i * 1.1))
const corners = [grid(0, 0), grid(9, 0), grid(9, 20), grid(0, 20)]
const passes = span(5).map((i): [Place, Place] => {
  const ends: [Place, Place] = [grid(0, 2 + i * 4), grid(9, 2 + i * 4)]
  return i % 2 ? [ends[1], ends[0]] : ends
})
const sweep = [at(0, 0), ...passes.flat()]

const fact = (label: string, value: string) => ({ label, value })
const scene = { bearing: 0, reference: [] as Place[], ring: null, outline: null }
const none = { mark: null, area: null, draw: null, warning: null, fix: null, start: HOME }

const PLANS: Record<Task, Plan> = {
  follow: {
    ...scene,
    ...none,
    path: flown,
    reference: followed,
    extent: [...flown, ...followed],
    facts: [fact('Recorrido', '58 m'), fact('Altura', '3,2 m'), fact('Duración', '45 s')],
  },
  watch: {
    ...scene,
    ...none,
    path: [HOME],
    reference: [at(-9.8, 8), at(-0.2, 8)],
    ring: circle(-5, 8),
    extent: circle(-5, 8, 7),
    facts: [fact('Altura', '4,0 m'), fact('El cruce empieza', 'a los 5 s'), fact('Duración', '45 s')],
  },
  search: {
    ...scene,
    ...none,
    path: sweep,
    outline: [...corners, corners[0] as Place],
    extent: corners,
    facts: [
      fact('Superficie', '180 m²'),
      fact('Pasadas', '5'),
      fact('Tarda unos', '31 s'),
      fact('Altura', '9,5 m'),
    ],
    area: {
      label: '9 × 20 m',
      sizes: [
        { value: '6x12', label: '6 × 12' },
        { value: '8x16', label: '8 × 16' },
        { value: '9x20', label: '9 × 20' },
      ],
      size: '9x20',
      rect: { width: 9, depth: 20 },
      handles: [
        { edge: 'width', at: grid(9, 10) },
        { edge: 'depth', at: grid(4.5, 20) },
        { edge: 'corner', at: grid(9, 20) },
      ],
    },
  },
  drill: {
    ...scene,
    ...none,
    path: [HOME, at(0, 4)],
    ring: circle(0, 0, 1),
    mark: at(0, 4),
    extent: circle(0, 2, 7),
    facts: [fact('Tiempo', '60 s'), fact('Última vez', has('kept') ? '95/100' : '—')],
  },
}

function draft(vertices: [number, number][], more: Partial<Draft>): Draft {
  return {
    grid: [
      ...span(21).map((y): [Place, Place] => [grid(0, y), grid(9, y)]),
      ...span(10).map((x): [Place, Place] => [grid(x, 0), grid(x, 20)]),
    ],
    vertices: vertices.map(([x, y]) => grid(x, y)),
    cursor: grid(4, 10),
    at: [4, 10],
    status: 'Marca al menos tres vértices',
    tone: 'info',
    badEdges: [],
    badPoints: [],
    strips: [],
    valid: false,
    ...more,
  }
}

const drawn = has('bad')
  ? draft(
      [
        [0, 0],
        [0, 12],
        [9, 0],
        [9, 12],
      ],
      {
        status: 'Los lados en rojo se cruzan. Mueve un vértice',
        tone: 'danger',
        badEdges: [
          [grid(0, 12), grid(9, 0)],
          [grid(9, 12), grid(0, 0)],
        ],
      },
    )
  : draft(
      [
        [0, 0],
        [9, 0],
        [9, 16],
        [5, 8],
        [0, 16],
      ],
      {
        status: '108 m², pasadas: 6',
        tone: 'ok',
        valid: true,
        strips: [
          [grid(0, 2), grid(9, 2)],
          [grid(9, 6), grid(0, 6)],
          [grid(0, 10), grid(3.8, 10)],
          [grid(6.2, 10), grid(9, 10)],
          [grid(9, 14), grid(8, 14)],
        ],
      },
    )

const task: Task = ['search', 'shape', 'draw', 'bad', 'warning'].some(has)
  ? 'search'
  : has('watch')
    ? 'watch'
    : has('drill')
      ? 'drill'
      : 'follow'

function plan(which: Task): Plan {
  const base = PLANS[which]
  if (has('astray')) return { ...base, warning: 'Desde aquí la maniobra no llega al final', fix: 'clearing' }
  if (which !== 'search' || !base.area) return base
  if (has('draw') || has('bad')) return { ...base, draw: drawn }
  if (has('shape'))
    return { ...base, area: { ...base.area, label: '108 m²', size: '', rect: null, handles: [] } }
  if (has('warning')) return { ...base, warning: 'No da tiempo en 45 s: llega a 6 de 8 pasadas' }
  return base
}

const connected = has('connected') || has('nomodel')
const video = !has('novideo')

const pilot: Pilot = connected
  ? {
      source: 'connected',
      observed: {
        picture: video,
        rows: [
          video
            ? { label: 'Vídeo', text: 'Con imagen', tone: 'ok' }
            : { label: 'Vídeo', text: 'Sin vídeo', tone: 'warn' },
          { label: 'GPS', text: 'Con posición', tone: 'ok' },
          has('nomodel')
            ? { label: 'Visión', text: 'Falta un modelo', tone: 'warn' }
            : { label: 'Visión', text: 'Activa', tone: 'ok' },
        ],
        seen: has('nomodel') ? null : 2,
        needsModel: has('nomodel'),
      },
      task,
      blocked: null,
      plan: null,
      review: false,
    }
  : {
      source: has('blocked') ? 'blocked' : has('offline') ? 'offline' : 'simulator',
      observed: null,
      task,
      blocked: has('blocked')
        ? { why: 'Estas maniobras se hacen con el perfil asistido.', fix: 'profile' }
        : null,
      plan: plan(task),
      review: has('kept') || has('review'),
    }

const lost = has('refloss')
const reviewed: Task = has('search') ? 'search' : has('watch') ? 'watch' : 'follow'
const length = lost ? 18.4 : 45

const moment = (seconds: number, text: string, tone: Moment['tone'], to: number | null = null): Moment => ({
  at: seconds,
  to,
  tone,
  text,
  time: `${seconds.toFixed(1).replace('.', ',')} s`,
})

const MOMENTS: Partial<Record<Task, Moment[]>> = {
  follow: [lost ? moment(18.4, 'Se perdió la referencia', 'warn') : moment(45, 'Maniobra completada', 'ok')],
  watch: [moment(5, 'Cruce simulado', 'info', 9), moment(45, 'Maniobra completada', 'ok')],
  search: [
    ...span(5).map((i) => moment(5.6 * (i + 1), `Pasada ${i + 1} de 5`, 'idle')),
    moment(31.2, 'Maniobra completada', 'ok'),
  ],
}

const review: Review = {
  ...PLANS[reviewed],
  task: reviewed,
  title: { follow: 'Sígueme', watch: 'Vigilar', search: 'Buscar', drill: '' }[reviewed],
  end: lost ? { text: 'Se perdió la referencia', tone: 'warn' } : { text: 'Maniobra completada', tone: 'ok' },
  length: reviewed === 'search' ? 31.2 : length,
  heights: span(181).map((i) => (reviewed === 'search' ? Math.min(9.5, 3 + i / 4) : 3 + Math.sin(i / 9) / 5)),
  top: reviewed === 'search' ? 11 : 4,
  moments: MOMENTS[reviewed] ?? [],
  facts:
    reviewed === 'search'
      ? [fact('Duración', '31,2 s'), fact('Pasadas completas', '5/5'), fact('Superficie', '180 m²')]
      : reviewed === 'watch'
        ? [fact('Duración', '45,0 s'), fact('Se movió del sitio', '0,0 m')]
        : [
            fact('Duración', `${length.toFixed(1).replace('.', ',')} s`),
            fact('Distancia media al piloto', '7,9 m'),
            fact('Lo más lejos', lost ? '12,1 m' : '8,6 m'),
          ],
  followed: {
    follow: 'Piloto virtual',
    watch: 'Punto de observación',
    search: 'Pasadas previstas',
    drill: '',
  }[reviewed],
  path: reviewed === 'follow' && lost ? flown.slice(0, 24) : PLANS[reviewed].path,
  reference: reviewed === 'follow' ? (lost ? followed.slice(0, 24) : followed) : [],
  strips: reviewed === 'search' ? passes : [],
  note: reviewed === 'search' ? 'Se mide el recorrido. La simulación no detecta objetos' : null,
}

let head: Playhead = {
  at: review.length * 0.6,
  playing: has('playing'),
  drone: review.path[Math.floor(review.path.length * 0.6)] ?? HOME,
  reference:
    reviewed === 'search' ? null : (review.reference[Math.floor(review.reference.length * 0.6)] ?? at(-5, 8)),
  visitor: null,
  now:
    reviewed === 'search'
      ? '3 de 5 pasadas'
      : reviewed === 'watch'
        ? 'A 9,4 m del punto'
        : 'A 8,1 m del piloto virtual',
}

export const slices = {
  pilot,
  flown: has('review') ? review : null,
  playhead: has('review') ? head : null,
} satisfies Partial<Slices>

/** What a click would change in it. */
export function answer(name: string, args: Record<string, unknown>): unknown {
  if (name === 'pilot.task') {
    const to = args.to as Task
    setSlice('pilot', { ...pilot, task: to, plan: plan(to) })
    return null
  }
  if (name === 'pilot.draw') {
    setSlice('pilot', { ...pilot, plan: { ...PLANS.search, draw: args.on ? drawn : null } })
    return null
  }
  if (name === 'pilot.seek' || name === 'pilot.play') {
    head = {
      ...head,
      ...(name === 'pilot.seek' ? { at: args.to as number } : { playing: args.on as boolean }),
    }
    setSlice('playhead', head)
    return null
  }
  if (name === 'pilot.close') {
    setSlice('flown', null)
    return null
  }
  return undefined
}
