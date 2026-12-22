export interface Stream {
  step: 'edit' | 'ready' | 'failed' | 'live' | 'interrupted' | 'confirm' | 'finished'
  interrupted: boolean
  /** The simulator: nothing is opened or sent. */
  rehearsal: boolean
  error: string | null
  server: string
  keySet: boolean
  overlay: boolean
  size: number
  rate: number
  /** kb/s of each choice of `rate`. */
  rates: number[]
  /** Seconds on air. */
  elapsed: number
  cuts: number
  flying: boolean
  /** There is a picture to send. */
  video: boolean
  /** Where a real publisher is; null in the rehearsal. */
  link: 'connecting' | 'retrying' | 'no_encoder' | 'sending' | null
  metrics: {
    kbps: number
    fps: number
    retries: number
    dropped: number
    invalid: number
    why: string | null
  } | null
}

export interface Panel {
  on: boolean
  scope: 'local' | 'lan' | 'tailscale'
  port: number
  state: 'off' | 'starting' | 'error' | 'active'
  error: string | null
  url: string | null
  devices: { id: string; name: string; minutes: number; connected: boolean }[]
}

export interface Cloud {
  on: boolean
  state: 'waiting' | 'linked' | 'unlinked'
  codeReady: boolean
  account: string | null
  quota: { used: number; total: number; warn: boolean } | null
  syncing: boolean
  status: string | null
  error: string | null
  /** Minutes since the last finished copy of this session. */
  syncedAgo: number | null
  /** Seconds. */
  retryIn: number | null
  paused: boolean
  skipped: number
  auto: boolean
  videos: boolean
  photos: boolean
  sightings: boolean
  live: boolean
}

declare module '../bridge/types' {
  interface Slices {
    stream: Stream
    links: { panel: Panel; cloud: Cloud }
  }
}
