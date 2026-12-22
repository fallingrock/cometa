import type { Act, Tone } from '../bridge/types'
import type { Step } from '../connect/types'

export interface Flag {
  name: string
  why: string
  tone: Tone
}

/** One of the 22 things the core looks at. */
export interface Check {
  id: string
  title: string
  value: string
  why: string
  action: string
  tone: Tone
  flags: Flag[]
}

export type Move = 'rollRight' | 'rollLeft' | 'pitchUp' | 'pitchDown' | 'yawRight' | 'yawLeft'

export interface Channel {
  name: string
  /** What the switch does, for the AUX channels. */
  does: string
  us: number
}

export interface Log {
  index: number
  bytes: number
  date: string | null
  volts: number | null
}

export interface Bench {
  board: string | null
  firmware: string | null
  /** The cable is out and the board is expected back. */
  waiting: string | null
  /** Degrees. `turn` is the heading since it was plugged in. */
  attitude: { roll: number; pitch: number; yaw: number; turn: number } | null
  verdict: string
  tone: Tone
  review: Check[]
  good: Check[]
  skipped: Check[]
  power: {
    cells: number | null
    volts: number | null
    amps: number | null
    /** Seconds, only once the battery figures are old. */
    age: number | null
    load: number | null
    celsius: number | null
  }
  axes: {
    state: 'idle' | 'running' | 'done'
    /** The movement being asked for. */
    move: Move | null
    prompt: string | null
    progress: number | null
    passed: number
    steps: Step[]
    start: Act
  }
  rc: { channels: Channel[]; lost: boolean; mode: number }
  failsafe: {
    title: string
    detail: string
    tone: Tone
    running: boolean
    passed: boolean
    failed: boolean
    steps: Step[]
    start: Act
  }
  blackbox: {
    /** Null until the board has said whether it has the chip. */
    supported: boolean | null
    used: number | null
    total: number | null
    state: 'idle' | 'downloading' | 'done' | 'cancelled' | 'failed'
    done: number
    size: number
    message: string
    file: string | null
    sha: string | null
    logs: Log[]
    start: Act
  }
  update: { note: string; tone: Tone; busy: boolean }
  report: Act
  reads: string
}

/** The pad read as for an ELRS radio. Null while the sticks are going out. */
export type StickTest = {
  pad: {
    left: [number, number]
    right: [number, number]
    /** Percent that would be sent, with the normal curve and with the ANGLE one. */
    axes: { name: string; plain: number; angle: number }[]
    lb: boolean
    rb: boolean
  } | null
} | null

declare module '../bridge/types' {
  interface Slices {
    bench: Bench
    sticks: StickTest
  }
}
