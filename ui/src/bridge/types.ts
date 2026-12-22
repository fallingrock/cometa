import type { Lang } from '../lib/t'

/**
 * What the core pushes, one interface per slice. It mirrors the structs in
 * crates/cometa/src/bridge: change both sides together. Texts arrive already
 * translated. `null` means «no data» and is drawn as a dash, never as zero.
 */
export type Tone = 'ok' | 'info' | 'warn' | 'danger' | 'idle'

/** Menu pages. The cockpit is the absence of a page. */
export type Page = 'connect' | 'maps' | 'flights' | 'vision' | 'autopilot' | 'assistant' | 'settings'

export type Part = 'heading' | 'horizon' | 'speed' | 'height' | 'battery' | 'summary' | 'link' | 'map'

export interface View {
  page: Page | null
  lang: Lang
  /** F8: the picture alone, with the instruments the pilot chose. */
  viewer: boolean
  /** H: flight data over the picture. */
  hud: boolean
  fullscreen: boolean
  /** What the F8 viewer shows over the picture. */
  parts: Part[]
  /** Reduced motion, from the settings or from the system. */
  still: boolean
  /** Problems logged since the pilot last looked. */
  unseen: number
  version: string
  os: 'mac' | 'windows' | 'linux'
}

export type Source = 'none' | 'neo' | 'elrs' | 'mavlink' | 'usb' | 'sim' | 'clip' | 'capture'

/** Up to 10 Hz. */
export interface Flight {
  source: Source
  /** «DJI Neo», «Simulador»… */
  name: string
  link: {
    stage: 'off' | 'connecting' | 'live' | 'lost' | 'error'
    /** «Conectando», «Sin señal». Empty while everything is right. */
    text: string
    tone: Tone
    /** Age of the last telemetry, ready to read: «12 ms». */
    age: string
  }
  flying: boolean
  airborne: number | null
  battery: { percent: number | null; volts: number | null; tone: Tone; stale: boolean } | null
  gps: { satellites: number | null; tone: Tone; home: string } | null
  /** «Altura» over the take-off point, «Altitud» by GPS. */
  heightLabel: string
  /** The figures this aircraft can give, in order. */
  readings: Reading[]
}

export type Reading = 'height' | 'speed' | 'climb' | 'distance' | 'throttle'

/** Up to 60 Hz: only what moves. */
export interface Motion {
  roll: number | null
  pitch: number | null
  heading: number | null
  height: number | null
  /** km/h */
  speed: number | null
  /** m/s, up is positive. */
  climb: number | null
  /** Metres to the take-off point. */
  distance: number | null
  /** Left x, left y, right x, right y, −1…1: what is being sent. */
  sticks: [number, number, number, number]
  gimbal: number | null
  /** 0…100 where the pilot flies the throttle directly. */
  throttle: number | null
}

export interface Act {
  label: string
  can: boolean
  /** Why not, or what to know before pressing. */
  why?: string | null
}

/** The controls of the cockpit. The core decides what each source offers. */
export interface Deck {
  /** SAFE: sticks do not reach the aircraft. */
  safe: (Act & { on: boolean }) | null
  main: (Act & { does: 'takeoff' | 'land' | 'arm' | 'disarm'; kind: 'primary' | 'warn' | 'danger' }) | null
  home: Act | null
  /** «Aterrizar ya», held for a second. */
  force: Act | null
  input: (Act & { now: 'pad' | 'keys' }) | null
  mode: (Act & { sport: boolean }) | null
  photo: Act | null
  record: (Act & { on: boolean; since: number | null }) | null
  capture: (Act & { on: boolean }) | null
  stream: (Act & { on: boolean }) | null
  vision: (Act & { on: boolean }) | null
  gimbal: { can: boolean; target: number } | null
}

/** Progress of the held button, 0…1. */
export type Hold = number

export interface Notice {
  title: string
  detail: string
  tone: Tone
}
export interface Toast extends Notice {
  id: number
}
export interface Alerts {
  /** The one thing to know now. */
  main: Notice | null
  second: Notice | null
  toasts: Toast[]
}

export interface Confirm {
  id: number
  title: string
  body: string
  /** Facts to check before answering. */
  points: string[]
  yes: string
  no: string
  tone: 'plain' | 'danger'
  /** Take-off by keyboard: the T key has to be proved first. */
  keyCheck: 'waiting' | 'done' | null
}

export interface Picture {
  live: boolean
  /** Empty while the picture is right: «Esperando el vídeo», «Vídeo detenido». */
  title: string
  detail: string
  credit: string
  fill: boolean
  inset: { label: string } | null
}

export interface Box {
  /** 0…1 of the picture. */
  x: number
  y: number
  w: number
  h: number
  label: string
  tone: Tone
}

/** Height since take-off: the line between the picture and the instruments. */
export interface Trace {
  /** One height per step, in metres. */
  heights: number[]
  /** Height at the top of the drawing. */
  top: number
  /** 0…1 along the flight. */
  photos: number[]
  takes: [number, number][]
}

export interface MiniMap {
  /** Address of the picture; it changes when the core draws a new one. */
  src: string | null
  scale: string
  credit: string
  note: string
  trail: [number, number][]
  marks: {
    kind: 'drone' | 'pilot' | 'home' | 'last' | 'traffic'
    x: number
    y: number
    turn: number | null
    label: string
    stale: boolean
  }[]
}

export interface Around {
  wind: { text: string; from: number | null; tone: Tone } | null
  zone: { text: string; tone: Tone } | null
}

export interface Diagnosis {
  rows: { label: string; value: string; tone: Tone }[]
}

/** Only in the simulator and its recorded clips. */
export interface Practice {
  paused: boolean
  clip: { chapter: number; chapters: string[]; at: number; length: number } | null
  scene: string
  /** A guided manoeuvre: waiting for the pilot, flying or just finished. */
  lesson: {
    state: 'ready' | 'running' | 'ended'
    title: string
    status: string
    detail: string
    tone: Tone
    start: Act | null
  } | null
  /** Manual exercise in three steps. */
  drill: { step: number; label: string; detail: string; progress: number; done: boolean } | null
}

export interface Slices {
  view: View
  flight: Flight
  motion: Motion
  deck: Deck
  hold: Hold
  alerts: Alerts
  confirm: Confirm | null
  picture: Picture
  boxes: Box[]
  trace: Trace
  mini: MiniMap | null
  around: Around
  practice: Practice | null
  /** Only while the link panel is open. */
  diagnosis: Diagnosis
}
