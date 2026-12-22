import type { Slices } from '../bridge/types'

/** What this page would receive from the core. */
export const slices = {} satisfies Partial<Slices>

/** What a click would change in it. */
export function answer(_name: string, _args: Record<string, unknown>): unknown {
  return undefined
}
