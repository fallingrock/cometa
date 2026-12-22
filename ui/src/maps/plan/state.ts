import { signal } from '@preact/signals'
import { useEffect } from 'preact/hooks'
import { call, useSlice } from '../../bridge/client'
import type { Plan, Profile, Route } from './types'

export const route = signal<{ rev: number; points: Route }>({ rev: -1, points: [] })
export const profile = signal<Profile | null>(null)
/** Which part of the panel is open. */
export const view = signal<'points' | 'plans' | 'flight' | 'grid'>('points')
/** The place of the route under the cursor of the profile. */
export const hover = signal<[number, number] | null>(null)
/** The corners a grid would cover: the middle of what is seen. */
export const area = signal<[number, number][] | null>(null)
/** The middle of the map, for what is placed without pointing. */
export const center = signal<[number, number] | null>(null)

let routeAsked = -1
let profileAsked = ''

/**
 * Fetches the points and the profile again only when they change. Called in one
 * place: what draws the map, which is there for as long as the mode is.
 */
export function usePlanData(): Plan | undefined {
  const plan = useSlice('plan')
  const rev = plan?.rev
  const survey = plan?.surveyRev
  useEffect(() => {
    if (rev === undefined || rev === routeAsked) return
    routeAsked = rev
    call<typeof route.value>('plan.points')
      .then((got) => {
        route.value = got
      })
      .catch(() => {
        routeAsked = -1
      })
  }, [rev])
  useEffect(() => {
    const key = `${survey}/${rev}`
    if (survey === undefined || key === profileAsked) return
    profileAsked = key
    call<Profile>('plan.profile')
      .then((got) => {
        // Empty while it is computed: the last one stays on screen until then.
        if (got.dist.length) profile.value = got
      })
      .catch(() => {
        profileAsked = ''
      })
  }, [survey, rev])
  return plan
}
