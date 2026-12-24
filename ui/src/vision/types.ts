import type { Tone } from '../bridge/types'

export type Mode = 'surveillance' | 'census' | 'fire'

export interface Engine {
  id: string
  name: string
  on: boolean
  state: 'off' | 'loading' | 'ready' | 'error'
  /** The processor that runs it, or why it cannot. */
  detail: string
}

export interface Seen {
  label: string
  count: number
  /** Best confidence, 0…100. */
  conf: number
  /** Kept long enough to count as a sighting. */
  sure: boolean
  tone: Tone
}

/** The engine that uses the graphics card. Cometa can add it on Windows. */
export interface Graphics {
  /** `restart`: put or taken away while the other engine runs. */
  state: 'off' | 'on' | 'restart'
  /** Bytes of the download. */
  size: number
  work: Work | null
  /** Some file of the models is changing, or a model is being measured. */
  busy: boolean
  /** Why files cannot be changed now. */
  blocked: string | null
  /** Cometa can restart now without losing anything. */
  restarts: boolean
}

export interface Vision {
  tab: 'live' | 'models'
  on: boolean
  state: 'off' | 'needs_model' | 'error' | 'no_video' | 'starting' | 'live'
  words: string
  tone: Tone
  problem: string
  mode: Mode
  modes: { id: Mode; label: string; hint: string }[]
  confidence: number
  sound: boolean
  /** Every alert sound is off in Settings. */
  muted: boolean
  vibration: boolean
  /** The models that can look for what the mode asks. */
  models: Engine[]
  gpu: Graphics | null
  /** There are models here, only none for this mode. */
  others: boolean
  recommended: { id: string; name: string } | null
  /** Pictures analysed each second. */
  rate: number | null
  /** Thrown away because they came too late. */
  late: number
  seen: Seen[]
  /** Kinds the models know and this mode does not show. */
  hidden: string[]
  mark: { label: string; can: boolean; why: string | null }
  /** The clips of the simulator can be opened from here. */
  examples: boolean
}

export type Topic = 'fauna' | 'people' | 'fire' | 'plants'
export type Profile = 'live' | 'occasional' | 'photo'

export interface Item {
  id: string
  name: string
  title: string
  topics: Topic[]
  video: boolean
  installed: boolean
  damaged: boolean
  inUse: boolean
  size: number | null
}

export interface Weight {
  key: string
  name: string
  size: number
  installed: boolean
  active: boolean
  damaged: boolean
  update: boolean
  /** A warning about how this computer is expected to take it. */
  advice: string | null
}

export interface Outcome {
  picture?: string
  boxes?: { x: number; y: number; w: number; h: number; label: string }[]
  top?: { label: string; percent: number }[]
  /** Least green crown. */
  green?: number | null
  error?: string
}

export interface Speed {
  profile: Profile
  p95: number
  ms: number
  fps: number
  late: number
  samples: number
  provider: string
  /** Measured on the recorded clip, not on one picture. */
  clip: boolean
}

export interface Card {
  id: string
  name: string
  title: string
  good: string
  bad: string
  video: boolean
  classes: string[]
  more: number
  license: string
  publisher: string | null
  /** A file of the user's: where it has to be. */
  file: string | null
  size: number | null
  state: 'ready' | 'missing' | 'damaged'
  inUse: boolean
  /** Vision is on and this model is looking. */
  watching: boolean
  example: string | null
  result: Outcome | null
  speed: Speed | null
  weights: Weight[]
}

export interface Work {
  kind: 'download' | 'verify' | 'measure' | 'import' | 'files' | 'gpu'
  /** Empty when it belongs to no model of the list. */
  id: string
  /** 0…1, or null when nobody knows. */
  value: number | null
  done: number
  of: number
  cancel: boolean
}

export interface Models {
  items: Item[]
  card: Card | null
  work: Work | null
  /** Why files cannot be changed now. */
  blocked: string | null
  warning: string | null
}

declare module '../bridge/types' {
  interface Slices {
    vision: Vision
    models: Models
  }
}
