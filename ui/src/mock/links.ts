import type { Assistant } from '../assistant/types'
import { setSlice } from '../bridge/client'
import type { Slices } from '../bridge/types'
import type { Cloud, Panel, Stream } from '../settings/links-types'
import { has } from './words'

/** Assistant: `chat`, `streaming`, `needs`, `provider`, `local-ai`, `nokey`, `voice`, `listening`, `download`, `aierror`. */
const provider = has('provider') || has('nokey') ? 'anthropic' : has('local-ai') ? 'ollama' : 'none'
const chat = [
  { mine: true, text: '¿Qué tiempo hace?' },
  {
    mine: false,
    text: 'Viento de 3 m/s del noroeste, rachas de 6 m/s. Sin lluvia prevista en la próxima hora.',
  },
  { mine: true, text: '¿Puedo volar aquí con este viento?' },
  {
    mine: false,
    text: 'Con **3 m/s** un dron pequeño vuela, pero ten en cuenta:\n\n- Las rachas llegan a 6 m/s\n- A 40 m sopla más que en el suelo\n- Vuelve con batería de sobra: el regreso puede ser contra el viento\n\nLa decisión es tuya.',
  },
]
const talking = has('chat') || has('streaming') || has('needs') || has('aierror')

const assistant: Assistant = {
  prompts: [
    '¿Qué tiempo hace?',
    '¿Hay espacio aéreo restringido?',
    '¿Hay tráfico cerca?',
    '¿Cuál fue el último vuelo?',
  ],
  provider,
  model: provider === 'none' || has('nokey') ? '' : provider === 'ollama' ? 'llama3.2:3b' : 'claude-sonnet-5',
  needsKey: provider === 'anthropic',
  hasKey: provider === 'anthropic' && !has('nokey'),
  ready: provider !== 'none' && !has('nokey'),
  models: { loading: false, list: null, error: null },
  share: { telemetry: has('chat'), archive: false, history: false },
  messages: [
    ...(talking ? chat : []),
    ...(has('streaming') || has('needs') ? [{ mine: true, text: 'Cuéntame cómo calibrar la brújula' }] : []),
    ...(has('needs') ? [{ mine: false, text: 'No sé contestar eso sin un proveedor de IA.' }] : []),
  ],
  partial: has('streaming') ? 'Para calibrar la brújula, aléjate de coches y de metal y' : null,
  error: has('aierror')
    ? { text: 'El proveedor no respondió en 60 s. Vuelve a intentarlo.', tone: 'warn' }
    : null,
  needsProvider: has('needs'),
  demo: false,
  voice: {
    on: has('voice') || has('listening') || has('download'),
    state: has('listening') ? 'listening' : 'idle',
    note: '',
    flying: false,
    level: 0.6,
    seconds: 2,
    limit: 8,
    model: has('download') ? 'missing' : 'ready',
    modelBytes: 59_707_625,
    canDownload: true,
    download: null,
    downloadError: null,
    compiled: true,
  },
}

/** Broadcast: `ready`, `live`, `cut`, `stop`, `done`, `bad`, `rehearsal`, `noimage`. */
const step = has('stop')
  ? 'confirm'
  : has('live')
    ? 'live'
    : has('cut')
      ? 'interrupted'
      : has('done')
        ? 'finished'
        : has('bad')
          ? 'failed'
          : has('ready')
            ? 'ready'
            : 'edit'
const onAir = step === 'live' || step === 'interrupted' || step === 'confirm'
const stream: Stream = {
  step,
  interrupted: step === 'interrupted',
  rehearsal: has('rehearsal'),
  error:
    step === 'failed'
      ? 'La clave tiene entre 4 y 128 letras, números o signos, sin espacios ni tildes.'
      : null,
  server: 'rtmp://127.0.0.1:1935/live',
  keySet: step === 'ready',
  overlay: false,
  size: 1,
  rate: 2,
  rates: [6000, 4000, 2500, 1500],
  elapsed: onAir || step === 'finished' ? 754 : 0,
  cuts: step === 'interrupted' ? 1 : 0,
  flying: has('airborne'),
  video: !has('noimage'),
  link: onAir && !has('rehearsal') ? (step === 'interrupted' ? 'retrying' : 'sending') : null,
  metrics:
    onAir && !has('rehearsal')
      ? {
          kbps: 2480,
          fps: 30,
          retries: step === 'interrupted' ? 2 : 0,
          dropped: 3,
          invalid: 0,
          why: 'este equipo o el programa que recibe van justos',
        }
      : null,
}

/** Links: `panel`, `lan`, `tailscale`, `busyport`, `devices`; `linked`, `waiting`, `quota`, `syncing`, `cloudfail`. */
const panel: Panel = {
  on: has('panel') || has('lan') || has('tailscale') || has('busyport'),
  scope: has('lan') ? 'lan' : has('tailscale') ? 'tailscale' : 'local',
  port: 8090,
  state: has('busyport') ? 'error' : 'active',
  error: has('busyport') ? 'Puerto ocupado o sin permiso.' : null,
  url: has('busyport') ? null : has('lan') ? 'http://192.168.100.200:8090' : 'http://127.0.0.1:8090',
  devices: has('devices')
    ? [
        {
          id: 'a',
          name: 'iPhone de una persona con un nombre larguísimo para probar el corte',
          minutes: 0,
          connected: true,
        },
        { id: 'b', name: 'Tableta', minutes: 4320, connected: false },
      ]
    : [],
}
const linked = has('linked') || has('quota') || has('syncing') || has('cloudfail')
const cloud: Cloud = {
  on: linked,
  state: has('waiting') ? 'waiting' : linked ? 'linked' : 'unlinked',
  codeReady: true,
  account: linked ? 'piloto@ejemplo.es' : null,
  quota: linked
    ? { used: has('quota') ? 4_850_000_000 : 1_200_000_000, total: 5_000_000_000, warn: has('quota') }
    : null,
  syncing: has('syncing'),
  status: has('syncing') ? 'Subiendo 3 de 12' : null,
  error: has('cloudfail') ? 'No se pudo conectar con Cometapp Cloud.' : null,
  syncedAgo: 12,
  retryIn: has('cloudfail') ? 40 : null,
  paused: false,
  skipped: has('quota') ? 4 : 0,
  auto: true,
  videos: false,
  photos: true,
  sightings: true,
  live: false,
}

/** What this page would receive from the core. */
export const slices = { assistant, stream, links: { panel, cloud } } satisfies Partial<Slices>

/** A small drawing with the look of a QR, to see the layout. */
const qr = Array.from({ length: 29 * 29 }, (_, i) => [i % 29, Math.floor(i / 29)] as const)
  .filter(([x, y]) => (x * 7 + y * 13 + x * y) % 5 < 2)
  .map(([x, y]) => `M${x} ${y}h1v1h-1z`)
  .join('')

/** What a click would change in it. */
export function answer(name: string, args: Record<string, unknown>): unknown {
  if (name === 'links.pairing') return { code: '482 913', size: 29, path: qr }
  if (name === 'cloud.code') return { code: 'KTRM-4821', url: 'https://app.cometapp.org/device' }
  if (name === 'links.port') return { error: null }
  if (name === 'assistant.preview')
    return { text: `Eres el asistente de Cometa.\n\nuser: ${args.text || '(tu pregunta)'}` }
  if (name === 'assistant.share')
    setSlice('assistant', { ...assistant, share: { ...assistant.share, [args.what as string]: args.on } })
  return undefined
}
