import { setSlice } from '../bridge/client'
import type { Slices } from '../bridge/types'
import type { Card, Item, Models, Vision, Weight } from '../vision/types'
import '../vision/types'
import { has } from './words'

/**
 * `?page=vision&mock=flying,vision` is the live tab at work. Also: `voff`,
 * `nomodel`, `novideo`, `verror`, `starting`, `quiet`, `many`, `muted`, the
 * graphics card on Windows: `gpu`, `gpuload`, `gputry`, `gpuon`, `gpurestart`
 * and, with `models`: `downloading`, `verifying`, `measuring`, `blocked`,
 * `damaged`, `missing`, `bird`, `local`, `tried`, `failed`, `long`.
 */
const picture = (name: string) => new URL(`../../../crates/cometa/assets/demo/${name}`, import.meta.url).href

const long = has('long')
const none = has('nomodel')

const state = none
  ? 'needs_model'
  : has('voff')
    ? 'off'
    : has('verror')
      ? 'error'
      : has('novideo')
        ? 'no_video'
        : has('starting')
          ? 'starting'
          : 'live'
const WORDS = {
  needs_model: ['Falta un modelo', 'warn'],
  off: ['Apagada', 'idle'],
  error: ['El motor de visión ha fallado', 'danger'],
  no_video: ['Esperando el vídeo', 'info'],
  starting: ['Preparando el análisis', 'info'],
  live: ['Analizando', 'ok'],
} as const

const on = !none && !has('voff')

const adding = has('gpuload') || has('gputry')
const gpu: Vision['gpu'] = {
  state: has('gpuon') ? 'on' : has('gpurestart') ? 'restart' : 'off',
  size: 25_111_930,
  work: !adding
    ? null
    : {
        kind: 'gpu',
        id: '',
        value: has('gputry') ? null : 0.42,
        done: has('gputry') ? 25_111_930 : 10_547_010,
        of: has('gputry') ? 0 : 25_111_930,
        cancel: true,
      },
  busy: adding,
  blocked: has('blocked') ? 'Desconecta el dron antes de cambiar archivos.' : null,
  restarts: true,
}

const vision: Vision = {
  tab: has('models') ? 'models' : 'live',
  on,
  state,
  words: WORDS[state][0],
  tone: WORDS[state][1],
  problem: has('verror') ? 'No se pudo cargar ONNX Runtime' : '',
  mode: 'surveillance',
  modes: [
    { id: 'surveillance', label: 'Vigilancia', hint: 'Para ver qué hay: personas, animales y vehículos.' },
    { id: 'census', label: 'Censo', hint: 'Para contar árboles desde arriba, mirando las copas.' },
    { id: 'fire', label: 'Incendio', hint: 'Para buscar humo y llamas en el monte.' },
  ],
  confidence: 0.25,
  sound: true,
  muted: has('muted'),
  vibration: true,
  models: none
    ? []
    : [
        {
          id: 'yolo26n-coco',
          name: 'YOLO26n · RGB',
          on: true,
          state: on ? (has('starting') ? 'loading' : has('verror') ? 'error' : 'ready') : 'off',
          detail: has('verror') ? 'No se pudo cargar ONNX Runtime' : 'CoreML',
        },
        {
          id: 'megadetector-mit',
          name: long
            ? 'MegaDetector V6 MIT de la universidad de Extremadura, revisión 14'
            : 'MegaDetector V6 MIT',
          on: has('many'),
          state: has('many') ? 'ready' : 'off',
          detail: has('many') ? 'CoreML' : '',
        },
      ],
  gpu: adding || ['gpu', 'gpuon', 'gpurestart'].some(has) ? gpu : null,
  others: has('other'),
  recommended: { id: 'yolo26n-coco', name: 'YOLO26n · RGB' },
  rate: state === 'live' ? (has('many') ? 4.3 : 11.8) : null,
  late: has('many') ? 37 : 0,
  seen:
    state !== 'live' || has('quiet')
      ? []
      : [
          { label: 'Persona', count: 1, conf: 87, sure: true, tone: 'danger' },
          { label: 'Animal', count: 2, conf: 92, sure: true, tone: 'ok' },
          ...(has('many')
            ? [
                { label: 'Vehículo', count: 128, conf: 54, sure: false, tone: 'warn' as const },
                { label: 'Camión cisterna', count: 3, conf: 41, sure: false, tone: 'warn' as const },
              ]
            : []),
        ],
  hidden: has('many') ? ['Humo', 'Fuego'] : [],
  mark: {
    label: 'Marcar avistamiento',
    can: state === 'live',
    why: state === 'live' ? null : 'Requiere vídeo real',
  },
  examples: true,
}

const MODELS: [string, string, string, Item['topics'], boolean, number][] = [
  ['yolo26n-coco', 'YOLO26n · RGB', 'Fauna y entorno', ['people', 'fauna'], true, 5_040_417],
  ['forest-fire', 'Fire & Smoke', 'Fuego y humo', ['fire'], true, 9_805_935],
  ['forest-crowns', 'DeepForest', 'Copas y verdor', ['plants'], true, 129_120_707],
  ['tree-photo', 'DINOv2 · French Trees', 'Especies de árboles', ['plants'], false, 43_477_373],
  ['megadetector-mit', 'MegaDetector V6 MIT', 'Fauna y entorno', ['people', 'fauna'], true, 29_205_894],
  ['rfdetr-medium', 'RF-DETR Medium', 'Fauna y entorno', ['people', 'fauna'], true, 131_947_886],
  ['wildlife-na', 'UWyo · Wildlife', 'Fauna norteamericana', ['fauna'], true, 38_159_204],
  ['forest-smoke', 'YOLO26s · Wildfire Smoke', 'Humo forestal', ['fire'], true, 38_054_802],
  ['forest-smoke-nano', 'YOLO11n · FireSmockDetect', 'Humo forestal', ['fire'], true, 11_108_812],
  ['thermal-fire', 'YOLO26 · Thermal Fire', 'Fuego térmico', ['fire'], true, 38_167_504],
  ['bird-photo', 'ConvNeXt · European Birds', 'Aves europeas', ['fauna'], false, 33_842_006],
  ['yolo26m-bambi', 'BAMBI · térmico', 'Fauna en térmica', ['fauna'], true, 40_934_604],
]

const items: Item[] = MODELS.map(([id, name, title, topics, video, size]) => ({
  id,
  name,
  title,
  topics,
  video,
  size,
  installed: !none && (id === 'yolo26n-coco' || id === 'bird-photo'),
  damaged: has('damaged') && id === 'yolo26n-coco',
  inUse: !none && id === 'yolo26n-coco',
}))

const SIZES: [string, string, number][] = [
  ['n', 'N FP16', 5_040_417],
  ['s-fp16', 'S FP16', 19_400_000],
  ['m-fp16', 'M FP16', 39_100_000],
  ['l-fp16', 'L FP16', 50_300_000],
  ['x-fp16', 'X FP16', 112_000_000],
  ['n-fp32', 'N FP32', 9_800_000],
  ['s', 'S FP32', 38_100_000],
  ['m', 'M FP32', 81_900_000],
  ['l', 'L FP32', 99_600_000],
  ['x', 'X FP32', 223_000_000],
]

function weights(id: string): Weight[] {
  const here = items.find((one) => one.id === id)?.installed
  if (id === 'yolo26m-bambi') return []
  const rows = id === 'yolo26n-coco' ? SIZES : ([['only', 'INT8', 34_000_000]] as typeof SIZES)
  return rows.map(([key, name, size], i) => ({
    key,
    name,
    size,
    installed: !!here && !has('missing') && (i === 0 || i === 4),
    active: !!here && !has('missing') && i === 0,
    damaged: has('damaged') && i === 0,
    update: false,
    advice: i === 4 || i === 9 ? 'Viable · prueba su rendimiento' : null,
  }))
}

function card(id: string): Card {
  const one = items.find((item) => item.id === id) ?? (items[0] as Item)
  const bird = one.id === 'bird-photo'
  const local = one.id === 'yolo26m-bambi'
  const tried = has('tried')
  const rows = weights(one.id)
  return {
    id: one.id,
    name: long ? `${one.name} · conversión de la comunidad para cámaras de poca luz` : one.name,
    title: one.title,
    good: bird
      ? 'El ave de una foto de cerca, entre 50 especies europeas.'
      : 'Personas, animales y vehículos en el vídeo en color. El primero que conviene probar.',
    bad: bird
      ? 'No analiza vídeo y siempre propone algo. Centra el ave en la foto.'
      : 'No dice qué especie es. Con cámara térmica no sirve.',
    video: one.video,
    classes: bird ? ['Carbonero común', 'Herrerillo', 'Petirrojo'] : ['Persona', 'Vehículo', 'Animal'],
    more: bird ? 47 : 0,
    license: bird ? 'MIT' : 'AGPL-3.0',
    publisher: local ? null : 'Hugging Face',
    file: local ? 'yolo26m-bambi.onnx' : null,
    size: one.size,
    state: one.damaged ? 'damaged' : rows.some((w) => w.active) ? 'ready' : 'missing',
    inUse: one.inUse,
    watching: one.inUse && on,
    example: local || one.id === 'thermal-fire' ? null : picture(bird ? 'great-tit.jpg' : 'frame-13.jpg'),
    result: has('failed')
      ? { error: 'No se pudo abrir la imagen' }
      : !tried
        ? null
        : bird
          ? {
              picture: picture('great-tit.jpg'),
              top: [
                { label: 'Carbonero común', percent: 96.4 },
                { label: 'Herrerillo común', percent: 2.1 },
                { label: 'Carbonero garrapinos', percent: 0.4 },
              ],
            }
          : {
              picture: picture('frame-13.jpg'),
              boxes: [{ x: 0.22, y: 0.12, w: 0.55, h: 0.78, label: 'Animal 91 %' }],
            },
    speed: tried
      ? {
          profile: bird ? 'photo' : 'live',
          p95: 71,
          ms: 64,
          fps: 15.6,
          late: 0,
          samples: 30,
          provider: 'CoreML',
          clip: !bird,
        }
      : null,
    weights: rows,
  }
}

const work: Models['work'] = has('downloading')
  ? { kind: 'download', id: 'yolo26n-coco', value: 0.42, done: 2_100_000, of: 5_040_417, cancel: true }
  : has('verifying')
    ? { kind: 'verify', id: 'yolo26n-coco', value: 0.6, done: 66_000_000, of: 112_000_000, cancel: true }
    : has('measuring')
      ? { kind: 'measure', id: 'yolo26n-coco', value: 0.4, done: 12, of: 30, cancel: true }
      : null

const models: Models = {
  items,
  card: card(
    has('bird')
      ? 'bird-photo'
      : has('local')
        ? 'yolo26m-bambi'
        : has('missing')
          ? 'forest-fire'
          : 'yolo26n-coco',
  ),
  work,
  blocked: has('blocked') ? 'Desconecta el dron antes de cambiar archivos.' : null,
  warning: null,
}

export const slices = { vision, models } satisfies Partial<Slices>

/** What a click would change in it. */
export function answer(name: string, args: Record<string, unknown>): unknown {
  if (name === 'vision.tab') setSlice('vision', Object.assign(vision, { tab: args.tab }) && { ...vision })
  if (name === 'vision.set') setSlice('vision', Object.assign(vision, { on: args.on }) && { ...vision })
  if (name === 'vision.mode') setSlice('vision', Object.assign(vision, { mode: args.mode }) && { ...vision })
  if (name === 'models.show') setSlice('models', { ...models, card: card(args.id as string) })
  return undefined
}
