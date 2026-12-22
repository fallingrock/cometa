import type { Act, Notice, Tone } from '../bridge/types'
import type { Option } from '../kit/controls'

export type Family = 'neo' | 'fpv' | 'usb' | 'mav' | 'sim'

export interface Step {
  label: string
  detail: string
  state: 'todo' | 'now' | 'done' | 'failed'
}

export interface Connect {
  /** What the pilot is looking at; it starts on the last one used. */
  family: Family
  stage: 'idle' | 'connecting' | 'live' | 'closing' | 'error'
  /** Under the name: what it is, or how the link is. */
  note: string
  tone: Tone
  /** The white button. */
  go: Act
  /** Cancel while connecting, disconnect afterwards. */
  stop: Act | null
  steps: Step[]
  problem: Notice | null
  neo: { ssid: string; hasKey: boolean; paired: boolean }
  fpv: {
    ports: Option<string>[]
    port: string
    channel: string
    channels: Option<string>[]
    baud: string
    bauds: Option<string>[]
    angle: boolean
    /** The HDMI grabber with the goggles picture. */
    video: { devices: Option<string>[]; device: string; open: boolean; note: string; tone: Tone }
  }
  mav: { endpoint: string; presets: { label: string; endpoint: string }[]; host: string }
  sim: {
    craft: string
    crafts: Option<string>[]
    scenes: { id: string; name: string; detail: string; picture: string }[]
    scene: string
  }
}

declare module '../bridge/types' {
  interface Slices {
    connect: Connect
  }
}
