import type { Bench, Check, StickTest } from '../bench/types'
import type { Slices, Tone } from '../bridge/types'
import type { Step } from '../connect/types'
import { act, has } from './words'

/**
 * `?mock=live&family=usb&page=connect` opens the bench. Words: axes, moved, rx,
 * nolink, failsafe, passed, failed, download, saved, broken, waiting, reading,
 * armed, long, noflash, checking; pad and nopad for the dry run of the pad.
 */

const check = (id: string, title: string, value: string, why: string, tone: Tone, action = ''): Check => ({
  id,
  title,
  value,
  why,
  action,
  tone,
  flags: [],
})

const reading = has('reading')
const armed = has('armed')

const review: Check[] = [
  check(
    'B09',
    'Acelerómetro calibrado',
    '',
    'El acelerómetro no está calibrado.',
    'danger',
    'Calíbralo en el Configurator de Betaflight, sobre una superficie plana. Cometa no escribe en la FC.',
  ),
  armed
    ? check(
        'B08',
        'Banderas de armado',
        '',
        'El dron está armado.',
        'danger',
        'Quita la batería ya, sin acercar las manos a las hélices.',
      )
    : {
        ...check(
          'B08',
          'Banderas de armado',
          '',
          'Hay banderas que conviene revisar: mira la explicación de cada una.',
          'warn',
        ),
        flags: [
          {
            name: 'CLI',
            why: 'Hay un CLI abierto (lo dejó el Configurator u otro programa). Desenchufa el USB y vuelve a enchufarlo.',
            tone: 'warn',
          },
          {
            name: 'RXLOSS',
            why: 'No llega señal del receptor. Es normal sin emisora encendida y enlazada.',
            tone: 'ok',
          },
        ],
      },
]

const good = [
  'Enlace MSP',
  'Firmware',
  'Placa',
  'Sensores',
  'Ciclo y carga',
  'Temperatura',
  'Acelerómetro (1 G)',
  'Giroscopio en reposo',
  'Nivel',
  'Caja negra (flash)',
  'Modos',
  'Receptor y puertos',
  'Failsafe',
].map((title, i) => check(`G${i}`, title, i % 2 ? 'BTFL · API 1.46' : '1,002 G', 'Mide 1 G en reposo.', 'ok'))

const skipped = [
  check('B13', 'Test guiado de ejes', '', 'Sin realizar: inicia el test guiado de ejes.', 'idle'),
  check('B14', 'Canales RC', '', 'Sin emisora · no aplica.', 'idle'),
]

const MOVES = [
  'Inclinar a la derecha',
  'Inclinar a la izquierda',
  'Subir el morro',
  'Bajar el morro',
  'Girar a la derecha',
  'Girar a la izquierda',
]
const axesDone = has('axesdone')
const axesRun = has('axes')
const outcome: Step[] = MOVES.map((label, i) =>
  axesDone
    ? i === 2
      ? { label, detail: 'Responde al revés', state: 'failed' }
      : { label, detail: 'Responde bien', state: 'done' }
    : axesRun && i < 2
      ? { label, detail: 'Responde bien', state: 'done' }
      : { label, detail: '', state: axesRun && i === 2 ? 'now' : 'todo' },
)

const running = has('failsafe')
const passed = has('passed')
const failed = has('failed')
const at = running ? 1 : failed ? 1 : passed ? 4 : -1
const failsafeSteps: Step[] = (
  [
    ['Comprobar el enlace', 'Con la emisora encendida'],
    ['Apagar la emisora', 'La placa tiene que notar que no está'],
    ['El gas baja solo', 'Lo que haría en vuelo'],
    ['Encender la emisora', 'El enlace tiene que volver'],
  ] as const
).map(([label, detail], i) => ({
  label,
  detail,
  state: i < at ? 'done' : i > at || at < 0 ? 'todo' : failed ? 'failed' : 'now',
}))

const lost = has('nolink')
const download = has('download')
const saved = has('saved')
const broken = has('broken')
const waiting = has('waiting')
const long = has('long')

const bench: Bench = {
  board: long ? 'BETAFPVG473_CON_UN_NOMBRE_LARGUISIMO_QUE_NO_CABE' : 'BETAFPVG473',
  firmware: waiting || reading ? null : 'Betaflight 4.5.3',
  waiting: waiting ? 'Desenchufado: esperando a que vuelva (3 de 8 s)' : null,
  attitude:
    waiting || reading
      ? null
      : has('moved')
        ? { roll: 24, pitch: -9, yaw: 214, turn: 30 }
        : { roll: -1.2, pitch: 3.4, yaw: 87, turn: 0 },
  verdict: reading
    ? 'Leyendo la placa'
    : has('fine')
      ? 'Todo en orden'
      : `${review.length} cosas por revisar`,
  tone: reading ? 'idle' : has('fine') ? 'ok' : 'danger',
  review: reading || has('fine') || waiting ? [] : review,
  good: reading || waiting ? [] : good,
  skipped: reading || waiting ? [] : skipped,
  power: {
    cells: reading ? null : armed ? 1 : 0,
    volts: reading ? null : armed ? 4.12 : 0.69,
    amps: reading ? null : 0.12,
    age: has('old') ? 7 : null,
    load: reading ? null : 35,
    celsius: reading ? null : 48,
  },
  axes: {
    state: axesDone ? 'done' : axesRun ? 'running' : 'idle',
    move: axesRun ? 'pitchUp' : null,
    prompt: axesRun ? 'Levanta el morro (unos 25°).' : null,
    progress: axesRun ? 0.45 : null,
    passed: axesDone ? 5 : axesRun ? 2 : 0,
    steps: outcome,
    start: act(axesDone ? 'Repetir la prueba' : 'Empezar la prueba', !reading && !download),
  },
  rc: {
    channels: reading
      ? []
      : [
          'Alabeo',
          'Cabeceo',
          'Guiñada',
          'Gas',
          'AUX1',
          'AUX2',
          'AUX3',
          'AUX4',
          'AUX5',
          'AUX6',
          'AUX7',
          'AUX8',
        ].map((name, i) => ({
          name,
          does: ['ARM', 'ANGLE, HORIZON', 'FLIP OVER AFTER CRASH', 'BEEPER'][i - 4] ?? '',
          us: lost ? (i === 3 ? 885 : 1500) : ([1720, 1350, 1500, 1180, 2000, 1500, 1000, 1000][i] ?? 1500),
        })),
    lost,
    mode: 2,
  },
  failsafe: {
    title: passed
      ? 'El failsafe funciona'
      : failed
        ? 'El failsafe ha fallado'
        : running
          ? 'Apaga la emisora'
          : 'Qué hace si pierde la emisora',
    detail: passed
      ? 'Prueba de failsafe superada: corte limpio y recuperación RC correcta.'
      : failed
        ? '15 s con la emisora apagada y el receptor sigue sin declarar pérdida de señal (¿repite el último valor?). Revisa el failsafe del receptor.'
        : running
          ? 'Enlace RC detectado. Ahora APAGA la emisora (sin hélices) y espera.'
          : 'Quita las hélices. Apagarás y encenderás la emisora mientras Cometa mira.',
    tone: passed ? 'ok' : failed ? 'danger' : running ? 'warn' : 'idle',
    running,
    passed,
    failed,
    steps: failsafeSteps,
    start: act(passed || failed ? 'Repetir la prueba' : 'Empezar la prueba', !reading && !download),
  },
  blackbox: {
    supported: reading ? null : !has('noflash'),
    used: reading ? null : 1_269_760,
    total: reading ? null : 16_777_216,
    state: download ? 'downloading' : saved ? 'done' : broken ? 'failed' : 'idle',
    done: download ? 520_000 : 0,
    size: download ? 1_269_760 : 0,
    message: broken ? 'Descarga incompleta: la FC solo entregó 4096 de 1269760 B. No se da por válida.' : '',
    file: saved ? 'blackbox-20261222-101500.bbl' : null,
    sha: saved ? '3f2a9c41d07b5e18' : null,
    logs: saved
      ? [
          { index: 1, bytes: 812_000, date: '2026-12-20T10:12:00', volts: 4.2 },
          { index: 2, bytes: 457_760, date: null, volts: null },
        ]
      : [],
    start: act(
      'Descargar la caja negra',
      !armed,
      armed ? 'No se descarga la caja negra con el dron armado.' : undefined,
    ),
  },
  update: has('checking')
    ? { note: 'Preguntando en GitHub…', tone: 'info', busy: true }
    : {
        note: 'Sin comprobar en internet: se compara con las versiones que trae Cometa.',
        tone: 'idle',
        busy: false,
      },
  report: act('Guardar el informe', !reading && !waiting),
  reads: '1520 lecturas pedidas, 0 rechazadas',
}

const sticks: StickTest = has('nopad')
  ? { pad: null }
  : {
      pad: {
        left: [0, 0.2],
        right: [0.5, -0.3],
        axes: [
          { name: 'Alabeo', plain: 28, angle: 41 },
          { name: 'Cabeceo', plain: -16, angle: -22 },
          { name: 'Guiñada', plain: 0, angle: 0 },
        ],
        lb: true,
        rb: false,
      },
    }

/** What this page would receive from the core. */
export const slices = { bench, sticks } satisfies Partial<Slices>

/** What a click would change in it. */
export function answer(_name: string, _args: Record<string, unknown>): unknown {
  return undefined
}
