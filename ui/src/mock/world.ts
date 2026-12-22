import type { Slices } from '../bridge/types'

/** What this page would receive from the core. */
// Without a core there is no scene: the mocks keep their painted picture.
export const slices = { scene: null, pose: null } satisfies Partial<Slices>

/** What a click would change in it. */
export function answer(_name: string, _args: Record<string, unknown>): unknown {
  return undefined
}
