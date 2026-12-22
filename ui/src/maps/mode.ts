import { type ReadonlySignal, signal } from '@preact/signals'
import type { ComponentChildren, ComponentType } from 'preact'
import type { Place } from '../map/MapView'
import type { Look, Over } from '../map/style'

/** Where a map opens: where the last one was left. */
export type Start =
  { bounds: [Place, Place] } | { center: Place; zoom: number; bearing?: number; pitch?: number }

export type ModeName = 'explore' | 'download' | 'plan' | 'compare' | 'forest'

/**
 * One way of using the map. The map is the same in all of them, so changing the
 * mode never moves the camera. What a mode draws on the map and what it writes
 * in its panel share their state through signals of its own module.
 */
export interface Mode {
  /** The column on the left. */
  Panel: ComponentType
  /** Pins and tools over the map. Inside it, `useMap` works. */
  OnMap?: ComponentType
  /** Under the map: a profile. */
  Below?: ComponentType
  /** Its lines and areas: the same object while nothing changes. */
  over?: ReadonlySignal<Over | undefined>
  /** Instead of the common map: it draws its own, with `children` inside one of them. */
  Instead?: ComponentType<{ start: Start; children: ComponentChildren }>
}

/** How the ground is drawn, the same in every mode. */
export const look = signal<Look>({ base: 'streets', relief: true })

export const mode = signal<ModeName>('explore')

export type Sight = { bounds: [Place, Place] } | { center: Place; zoom?: number }
/** Where the camera has been asked to go. */
export const asked = signal<Sight | null>(null)
/** Takes the camera somewhere, now or as soon as the map opens. */
export const goTo = (sight: Sight) => {
  asked.value = sight
}
