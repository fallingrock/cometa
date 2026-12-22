import { feed, setSlice, setStandIn } from '../bridge/client'
import type { Page, Slices } from '../bridge/types'
import { MAIN } from '../bridge/video'
import type { Family } from '../connect/types'
import type { Lang } from '../lib/t'
import { connect, family } from './connect'
import { act, has, query } from './words'

/**
 * Screens without a core, for design and screenshots: `?mock=flying`, or several
 * words: `?mock=ground,confirm&page=connect&lang=de`. Each page adds its own
 * pretend data in ./<page>.ts.
 */

function heights(): number[] {
  const out: number[] = []
  let h = 0
  for (let i = 0; i < 240; i++) {
    const x = i / 240
    const goal =
      x < 0.04 ? 0 : x < 0.16 ? 12 : x < 0.3 ? 26 : x < 0.42 ? 31 : x < 0.55 ? 17 : x < 0.72 ? 28 : 20.6
    h += (goal - h) * 0.075
    out.push(h + (h > 2 ? 0.5 * Math.sin(i * 0.7) + 0.4 * Math.sin(i * 0.23) : 0))
  }
  return out
}

const ground = has('ground')
const off = has('off')
const lost = has('lost')
const whoop = has('whoop')
const flying = !ground && !off

export const state: Slices = {
  view: {
    page: (query.get('page') as Page | null) ?? null,
    lang: (query.get('lang') as Lang | null) ?? 'es',
    viewer: has('viewer'),
    hud: true,
    fullscreen: false,
    parts: ['heading', 'horizon', 'speed', 'height', 'battery', 'summary', 'link', 'map'],
    still: false,
    unseen: has('unseen') ? 2 : 0,
    version: '1.14.0',
    os: 'mac',
  },
  flight: {
    source: off ? 'none' : whoop ? 'elrs' : has('neo') ? 'neo' : 'sim',
    name: whoop ? 'Meteor75 Pro' : has('neo') ? 'DJI Neo' : 'Simulador',
    link: lost
      ? { stage: 'lost', text: 'Sin señal', tone: 'danger', age: '6 s' }
      : { stage: 'live', text: '', tone: 'ok', age: '12 ms' },
    flying,
    airborne: flying ? 134 : null,
    battery: whoop
      ? { percent: null, volts: 3.92, tone: 'ok', stale: false }
      : { percent: has('low') ? 18 : 74, volts: 7.6, tone: has('low') ? 'warn' : 'ok', stale: lost },
    gps: whoop ? null : { satellites: 14, tone: 'ok', home: 'Punto de casa fijado' },
    heightLabel: 'Altura',
    readings: whoop ? ['throttle', 'climb'] : ['height', 'speed', 'climb', 'distance'],
  },
  motion: {
    roll: 0,
    pitch: 0,
    heading: 319,
    height: ground ? 0 : 20.6,
    speed: ground ? 0 : 18.7,
    climb: ground ? 0 : 0.4,
    distance: ground ? 0 : 136,
    sticks: ground ? [0, 0, 0, 0] : [0, 0.45, 0.2, 0],
    gimbal: -15,
    throttle: 42,
  },
  deck: {
    safe: has('safe') ? { ...act('Seguro'), on: true } : { ...act('Mandos activos'), on: false },
    main: off
      ? null
      : ground
        ? {
            ...act(
              'Despegar',
              !has('blocked'),
              has('blocked') ? 'Espera al GPS: 7 satélites de 12.' : undefined,
            ),
            does: 'takeoff',
            kind: 'primary',
          }
        : { ...act('Aterrizar'), does: 'land', kind: 'primary' },
    home: ground ? null : act('Volver a casa'),
    force: ground ? null : act('Aterrizar ya'),
    input: ground ? { ...act('Mando'), now: 'pad' } : null,
    mode: { ...act('Modo normal'), sport: false },
    photo: act('Foto'),
    record: { ...act('Grabar'), on: has('rec'), since: has('rec') ? 42 : null },
    capture: has('capture') ? { ...act('HDMI'), on: true } : null,
    stream: has('stream') ? { ...act('Emitiendo'), on: true } : null,
    vision: { ...act('Visión'), on: has('vision') },
    gimbal: { can: true, target: -15 },
  },
  hold: has('hold') ? 0.6 : 0,
  alerts: {
    main: lost
      ? {
          title: 'Sin datos desde hace 6 s',
          detail: 'El dron aplicará su propia maniobra; no la podemos comprobar.',
          tone: 'danger',
        }
      : has('low')
        ? { title: 'Batería al 18 %', detail: 'Vuelve ya: aterriza solo al 12 %.', tone: 'warn' }
        : null,
    second: null,
    toasts: has('toast')
      ? [
          { id: 1, title: 'Foto guardada', detail: '1920 × 1080', tone: 'ok' },
          { id: 2, title: 'Visión activada', detail: '', tone: 'info' },
        ]
      : [],
  },
  confirm: has('confirm')
    ? {
        id: 1,
        title: '¿Despegar?',
        body: 'El dron subirá a 1,2 m y se quedará quieto.',
        points: ['Batería al 74 %', '14 satélites, punto de casa fijado', 'Viento de 3 m/s del noroeste'],
        yes: 'Despegar',
        no: 'Cancelar',
        tone: 'plain',
        keyCheck: has('keys') ? 'waiting' : null,
      }
    : null,
  picture: {
    live: !has('novideo'),
    title: has('novideo') ? 'Esperando el vídeo' : '',
    detail: has('novideo') ? 'El dron ya responde. La imagen tarda unos segundos.' : '',
    credit: whoop || has('neo') || off ? '' : 'PNOA y MDT, IGN/CNIG, CC BY 4.0 scne.es',
    fill: true,
    inset: has('inset') ? { label: 'HDMI' } : null,
  },
  boxes: has('vision')
    ? [
        { x: 0.68, y: 0.5, w: 0.09, h: 0.16, label: 'Persona 87 %', tone: 'warn' },
        { x: 0.42, y: 0.43, w: 0.06, h: 0.07, label: 'Jabalí 61 %', tone: 'warn' },
      ]
    : [],
  trace: {
    heights: ground || off ? [] : heights(),
    top: 32,
    photos: ground ? [] : [0.34, 0.66],
    takes: ground
      ? []
      : has('rec')
        ? [
            [0.22, 0.56],
            [0.8, 1],
          ]
        : [[0.22, 0.56]],
  },
  mini: {
    src: '/world/demo-ortho-z17.jpg',
    scale: '50 m',
    credit: '',
    note: '',
    trail: ground
      ? []
      : [
          [0.35, 0.7],
          [0.42, 0.64],
          [0.48, 0.53],
          [0.56, 0.42],
          [0.67, 0.33],
        ],
    marks: [
      { kind: 'home', x: 0.35, y: 0.7, turn: null, label: 'Casa', stale: false },
      { kind: 'drone', x: ground ? 0.35 : 0.67, y: ground ? 0.7 : 0.33, turn: 42, label: '', stale: lost },
    ],
  },
  around: {
    wind: { text: '3 m/s', from: 315, tone: 'ok' },
    zone: has('zone') ? { text: 'Zona con aviso: CTR Reus', tone: 'warn' } : null,
  },
  practice: whoop
    ? null
    : {
        paused: has('paused'),
        clip: has('clip')
          ? { chapter: 1, chapters: ['Costa', 'Bosque', 'Embalse'], at: 34, length: 92 }
          : null,
        scene: 'Encinar de Prat de Comte, al atardecer',
        lesson: has('lesson')
          ? {
              state: 'ready',
              title: 'Sígueme',
              status: 'Centra los mandos',
              detail: '',
              tone: 'info',
              start: act('Empezar'),
            }
          : null,
        drill: has('drill')
          ? {
              step: 1,
              label: 'Avanza 4 m al norte',
              detail: '1,4 de 3 s, quedan 38 s',
              progress: 0.48,
              done: false,
            }
          : null,
      },
  diagnosis: {
    rows: [
      { label: 'Telemetría', value: '12 ms', tone: 'ok' },
      { label: 'Vídeo', value: '29,8 fps, 6,1 Mb/s', tone: 'ok' },
      { label: 'Paquetes perdidos', value: '0,2 %', tone: 'ok' },
      { label: 'Punto de casa', value: 'Fijado', tone: 'ok' },
      { label: 'Mando', value: 'Xbox Wireless Controller', tone: 'ok' },
    ],
  },
  connect,
}

for (const [name, value] of Object.entries(state)) setSlice(name as keyof Slices, value as never)

/** Clicks change the pretend state just enough to walk through the screens. */
setStandIn((name, args) => {
  console.info('→', name, args)
  if (name === 'page') setSlice('view', { ...state.view, page: args.to as Page })
  if (name === 'menu') {
    state.view = { ...state.view, page: state.view.page ? null : 'connect' }
    setSlice('view', state.view)
  }
  if (name === 'connect.family') setSlice('connect', family(args.to as Family))
})

/** The still picture goes through the same path as the video. */
async function picture() {
  const image = new Image()
  image.src = has('forest') ? '/img/Encinar.png' : '/img/Embalse.jpg'
  await image.decode()
  const w = 1280
  const h = 720
  const canvas = new OffscreenCanvas(w, h)
  const pen = canvas.getContext('2d')
  if (!pen) return
  const scale = Math.max(w / image.width, h / image.height)
  pen.drawImage(
    image,
    (w - image.width * scale) / 2,
    (h - image.height * scale) / 2,
    image.width * scale,
    image.height * scale,
  )
  const rgba = pen.getImageData(0, 0, w, h).data
  const out = new Uint8Array(24 + w * h * 3)
  const head = new DataView(out.buffer)
  head.setUint16(4, w, true)
  head.setUint16(6, h, true)
  head.setUint8(16, MAIN)
  for (let i = 0, j = 24; i < rgba.length; i += 4) {
    out[j++] = rgba[i] ?? 0
    out[j++] = rgba[i + 1] ?? 0
    out[j++] = rgba[i + 2] ?? 0
  }
  setInterval(() => feed(out.buffer), 200)
}
if (!has('novideo')) picture()

if (has('move')) {
  const start = performance.now()
  const turn = () => {
    const s = (performance.now() - start) / 1000
    setSlice('motion', {
      ...state.motion,
      roll: 12 * Math.sin(s),
      pitch: 6 * Math.sin(s * 0.7),
      heading: (319 + s * 12) % 360,
      height: 20.6 + Math.sin(s),
    })
    requestAnimationFrame(turn)
  }
  turn()
}
