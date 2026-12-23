import type { Tone } from '../bridge/types'
import type { Place } from '../map/MapView'

export type Task = 'follow' | 'watch' | 'search' | 'drill'

export interface Fact {
  label: string
  value: string
}

/** Where things fall on the map. The core places all of them. */
export interface Scene {
  /** Degrees the map is turned so that «ahead» is up. */
  bearing: number
  path: Place[]
  reference: Place[]
  ring: Place[] | null
  outline: Place[] | null
  /** What the camera keeps in sight. */
  extent: Place[]
}

export interface Area {
  label: string
  sizes: { value: string; label: string }[]
  /** Empty when it is none of the three. */
  size: string
  /** Null when the shape was drawn. */
  rect: { width: number; depth: number } | null
  handles: { edge: 'width' | 'depth' | 'corner'; at: Place }[]
}

export interface Draft {
  grid: [Place, Place][]
  vertices: Place[]
  cursor: Place
  /** Column and row of the cursor. */
  at: [number, number]
  status: string
  tone: Tone
  badEdges: [Place, Place][]
  badPoints: number[]
  strips: [Place, Place][]
  valid: boolean
}

export interface Plan extends Scene {
  facts: Fact[]
  warning: string | null
  /** From here it hits something; from the clearing it would not. */
  fix: 'clearing' | null
  start: Place
  /** The far mark of the manual exercise. */
  mark: Place | null
  area: Area | null
  draw: Draft | null
}

/** What the vision sees of a connected aircraft. */
export interface Observed {
  picture: boolean
  rows: { label: string; text: string; tone: Tone }[]
  seen: number | null
  needsModel: boolean
}

export interface Pilot {
  source: 'offline' | 'simulator' | 'blocked' | 'connected'
  observed: Observed | null
  task: Task
  blocked: { why: string; fix: 'camera' | 'profile' | 'air' | null } | null
  plan: Plan | null
  /** A finished exercise is kept and can be looked at. */
  review: boolean
}

export interface Moment {
  at: number
  to: number | null
  tone: Tone
  text: string
  time: string
}

export interface Review extends Scene {
  task: Task
  title: string
  end: { text: string; tone: Tone }
  length: number
  heights: number[]
  top: number
  moments: Moment[]
  facts: Fact[]
  followed: string
  strips: [Place, Place][]
  note: string | null
}

export interface Playhead {
  at: number
  playing: boolean
  drone: Place
  reference: Place | null
  visitor: Place | null
  now: string
}

declare module '../bridge/types' {
  interface Slices {
    pilot: Pilot
    flown: Review | null
    playhead: Playhead | null
  }
}
