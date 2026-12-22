import type { Tone } from '../bridge/types'

export type Provider = 'none' | 'ollama' | 'openai' | 'anthropic' | 'qdiv0' | 'nan'

export interface Voice {
  on: boolean
  state: 'idle' | 'listening' | 'transcribing' | 'problem'
  /** Why it is not listening, in words. */
  note: string
  flying: boolean
  /** Loudness of what is heard now, 0…1. */
  level: number
  seconds: number
  limit: number
  model: 'ready' | 'missing'
  modelBytes: number
  canDownload: boolean
  download: { done: number; total: number } | null
  downloadError: string | null
  compiled: boolean
}

export interface Assistant {
  prompts: string[]
  provider: Provider
  model: string
  needsKey: boolean
  hasKey: boolean
  /** Provider, key and model: it can answer anything. */
  ready: boolean
  models: { loading: boolean; list: string[] | null; error: string | null }
  share: { telemetry: boolean; archive: boolean; history: boolean }
  messages: { mine: boolean; text: string }[]
  /** The answer as it arrives; null when none is on the way. */
  partial: string | null
  error: { text: string; tone: Tone } | null
  /** The last question cannot be answered here. */
  needsProvider: boolean
  demo: boolean
  voice: Voice
}

declare module '../bridge/types' {
  interface Slices {
    assistant: Assistant
  }
}
