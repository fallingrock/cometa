import type { Act } from '../bridge/types'

/** What `?mock=…` asks for. */
export const query = new URLSearchParams(location.search)
const words = new Set((query.get('mock') || 'flying').split(','))
export const has = (word: string) => words.has(word)

export const act = (label: string, can = true, why?: string): Act => ({ label, can, why })
