/** The camera of the simulator as the core has it: metres east, north and up. */
export interface Camera {
  at: Vec
  f: Vec
  r: Vec
  u: Vec
  /** Tangent of half the horizontal field of view. */
  tan: number
}
export type Vec = [number, number, number]

export interface Pose extends Camera {
  drone: Vec
  /** East, north, heading (clockwise from north) and steps taken. */
  walker: [number, number, number, number] | null
}

/** The simulator's camera is on screen and the page may draw it. */
export interface Scene {
  version: string
  quality: number
  /** The core needs the pixels back: detection or a stream. */
  readback: boolean
  fast: boolean
  /** Milliseconds between two pictures, more or less: the closest number of refreshes. */
  rest: number
}

declare module '../bridge/types' {
  interface Slices {
    scene: Scene | null
    pose: Pose | null
  }
}
