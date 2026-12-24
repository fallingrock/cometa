import type { Camera, Pose, Vec } from './types'

/** Where trees change from the near mesh to the far one, and where they end (m). */
export const NEAR = [85, 95] as const
export const FAR = [240, 265] as const
const CLIP = [0.25, 4500] as const

const sub = (a: Vec, b: Vec): Vec => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
export const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
export const cross = (a: Vec, b: Vec): Vec => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
]
export const unit = (a: Vec): Vec => {
  const length = Math.hypot(...a) || 1
  return [a[0] / length, a[1] / length, a[2] / length]
}

/** Column-major rows: right, up, depth, and w = distance ahead. */
function rows(x: Vec, y: Vec, z: Vec, w: Vec, t: [number, number, number, number]) {
  // biome-ignore format: a matrix reads as a matrix
  return new Float32Array([
    x[0], y[0], z[0], w[0],
    x[1], y[1], z[1], w[1],
    x[2], y[2], z[2], w[2],
    t[0], t[1], t[2], t[3],
  ])
}

const scaled = (a: Vec, k: number): Vec => [a[0] * k, a[1] * k, a[2] * k]

/** View and projection of the core's camera, for a picture of that width over height. */
export function viewProjection({ at, f, r, u, tan }: Camera, aspect: number) {
  const [near, far] = CLIP
  const a = (far + near) / (far - near)
  const x = scaled(r, 1 / tan)
  const y = scaled(u, aspect / tan)
  return rows(x, y, scaled(f, a), f, [
    -dot(x, at),
    -dot(y, at),
    -dot(f, at) * a - (2 * far * near) / (far - near),
    -dot(f, at),
  ])
}

/** Where a point of the world falls, in fractions of the picture; `null` behind. */
export function project(camera: Camera, point: Vec, aspect: number): [number, number] | null {
  const m = viewProjection(camera, aspect)
  const at = (i: number) => m[i] as number
  const [x = 0, y = 0, w = 0] = [0, 1, 3].map(
    (row) => at(row) * point[0] + at(4 + row) * point[1] + at(8 + row) * point[2] + at(12 + row),
  )
  if (w <= 0) return null
  return [0.5 + (0.5 * x) / w, 0.5 - (0.5 * y) / w]
}

/** The static shadow of the sun over ±`half` metres around home. */
export function sunMatrix(sun: Vec, half: number) {
  const eye = scaled(sun, 300)
  const f = unit(scaled(eye, -1))
  const r = unit(cross(f, [0, 0, 1]))
  const u = cross(r, f)
  const [near, far] = [10, 700]
  const depth = 2 / (far - near)
  return rows(
    scaled(r, 1 / half),
    scaled(u, 1 / half),
    scaled(f, depth),
    [0, 0, 0],
    [-dot(r, eye) / half, -dot(u, eye) / half, -dot(f, eye) * depth - (far + near) / (far - near), 1],
  )
}

const lerp = (a: number, b: number, t: number) => a + (b - a) * t
const blend = (a: Vec, b: Vec, t: number): Vec => [
  lerp(a[0], b[0], t),
  lerp(a[1], b[1], t),
  lerp(a[2], b[2], t),
]

/**
 * Between two poses of the core, never beyond the newer one. A jump (a restart,
 * back to the clearing) is shown as a jump.
 */
export function between(a: Pose, b: Pose, t: number): Pose {
  if (t >= 1 || Math.hypot(...sub(b.at, a.at)) > 5) return b
  const k = Math.max(0, t)
  const f = unit(blend(a.f, b.f, k))
  const r = unit(cross(f, blend(a.u, b.u, k)))
  const walker =
    a.walker && b.walker
      ? (b.walker.map((v, i) => (i === 2 ? v : lerp(a.walker?.[i] ?? v, v, k))) as Pose['walker'])
      : b.walker
  return {
    at: blend(a.at, b.at, k),
    f,
    r,
    u: cross(r, f),
    tan: lerp(a.tan, b.tan, k),
    drone: blend(a.drone, b.drone, k),
    walker,
  }
}

/**
 * Splits trees (8 numbers each, east and north first) into the near and the far
 * mesh by their distance to the camera; in the band between, a tree is in both.
 * Returns how many went to each.
 */
export function sortTrees(stand: Float32Array, at: Vec, near: Float32Array, far: Float32Array) {
  let close = 0
  let distant = 0
  for (let i = 0; i < stand.length; i += 8) {
    const d = Math.hypot((stand[i] as number) - at[0], (stand[i + 1] as number) - at[1])
    if (d > FAR[1]) continue
    if (d <= NEAR[1]) {
      for (let k = 0; k < 8; k++) near[close * 8 + k] = stand[i + k] as number
      close++
    }
    if (d >= NEAR[0]) {
      for (let k = 0; k < 8; k++) far[distant * 8 + k] = stand[i + k] as number
      distant++
    }
  }
  return [close, distant] as const
}

export interface Grid {
  nx: number
  ny: number
  cell: number
  west: number
  south: number
  heights: Float32Array<ArrayBuffer>
}

/** Height of the ground (m above home), as the core computes it. */
export function groundHeight({ nx, ny, cell, west, south, heights }: Grid, e: number, n: number) {
  if (nx < 2 || ny < 2) return 0
  const x = Math.min(Math.max((e - west) / cell, 0), nx - 1)
  const y = Math.min(Math.max((n - south) / cell, 0), ny - 1)
  const i = Math.min(Math.floor(x), nx - 2)
  const j = Math.min(Math.floor(y), ny - 2)
  const at = (di: number, dj: number) => heights[(j + dj) * nx + i + di] as number
  return lerp(lerp(at(0, 0), at(1, 0), x - i), lerp(at(0, 1), at(1, 1), x - i), y - j)
}

/** Pixels to draw: the screen's times the quality, up to 1080p, in even numbers. */
export function pictureSize(width: number, height: number, ratio: number, scale: number) {
  let w = Math.max(width, 1) * Math.min(Math.max(ratio, 0.5), 4) * Math.min(Math.max(scale, 0.3), 1)
  let h = (w * Math.max(height, 1)) / Math.max(width, 1)
  const k = Math.min(1, 1920 / w, 1080 / h)
  w *= k
  h *= k
  const even = (v: number, min: number) => Math.max(min, Math.round(v / 2) * 2)
  return [even(w, 320), even(h, 180)] as const
}

/**
 * Lowers the resolution when the computer does not keep up, and raises it again
 * slowly. Fed with the milliseconds each drawn frame waited for its turn.
 */
export function governor() {
  let factor = 1
  let calm = 0
  let held = 0
  let window: number[] = []
  return (ms: number) => {
    window.push(ms)
    if (window.length < 90) return factor
    const typical = window.sort((a, b) => a - b)[60] as number
    window = []
    if (held > 0) held--
    // Below 50 frames a second: down at once, and stay down for a while.
    if (typical > 20 && factor > 0.5) {
      factor = Math.max(0.5, factor * 0.85)
      held = 20
      calm = 0
    } else if (typical < 17.5 && factor < 1 && !held && ++calm >= 4) {
      factor = Math.min(1, factor * 1.1)
      calm = 0
    }
    return factor
  }
}
