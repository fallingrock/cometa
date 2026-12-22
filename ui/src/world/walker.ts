import { type Grid, groundHeight } from './math'
import type { Pose, Vec } from './types'

/** Cross-sections of a garment from the ground up: x, y, z, half width, half depth. */
type Rings = [number, number, number, number, number][]
type Colour = [number, number, number]

const SIDES = 8
/** Enough for every part below. */
export const WALKER_VERTICES = 1024

/**
 * An articulated hiker, built where the core says it walks: six numbers a
 * vertex (position and colour, already lit by the sun).
 */
export function walkerMesh([e, n, heading, steps]: NonNullable<Pose['walker']>, grid: Grid, sun: Vec) {
  const ground = groundHeight(grid, e, n)
  const s = Math.sin(heading)
  const c = Math.cos(heading)
  const world = (x: number, y: number, z: number): Vec => [e + x * c + y * s, n - x * s + y * c, ground + z]
  const vertices: number[] = []
  const indices: number[] = []
  const part = (colour: Colour, rings: Rings) => {
    rings.forEach(([x, y, z, w, d], row) => {
      const start = vertices.length / 6
      for (let i = 0; i < SIDES; i++) {
        const turn = (2 * Math.PI * i) / SIDES
        const cos = Math.cos(turn)
        const sin = Math.sin(turn)
        const light =
          row + 1 === rings.length
            ? 1.18
            : 0.67 + 0.35 * Math.max(0, cos * sun[0] + sin * sun[1]) + 0.055 * row
        vertices.push(
          ...world(x + cos * w, y + sin * d, z),
          ...colour.map((v) => Math.min(1, (v * light) / 255)),
        )
      }
      if (row === 0) return
      for (let i = 0; i < SIDES; i++) {
        const a = start + i
        const b = start + ((i + 1) % SIDES)
        indices.push(a - SIDES, b - SIDES, b, a - SIDES, b, a)
      }
    })
  }

  const phase = steps
  const sway = 0.032 * Math.sin(2 * Math.PI * phase)
  const hip = 0.91 - 0.026 * Math.cos(4 * Math.PI * phase)
  const jacket: Colour = [242, 128, 27]
  const pack: Colour = [37, 62, 65]

  // The planted foot stays almost fixed on the ground at walking pace; the
  // returning one clears it. Each knee bends between two bones.
  for (const side of [-1, 1]) {
    const t = (phase + (side > 0 ? 0.5 : 0)) % 1
    const swing = Math.PI * Math.max(0, (t - 0.57) / 0.43)
    const y = t < 0.57 ? 0.383 - 1.344 * t : -0.383 * Math.cos(swing)
    const x = side * 0.105
    const [east, north] = world(x, y, 0)
    const foot = groundHeight(grid, east, north) - ground + Math.sin(swing) * 0.13
    const dz = hip - foot - 0.08
    const length = Math.max(Math.hypot(dz, y), 0.01)
    const bend = Math.sqrt(Math.max(0, 0.46 ** 2 - 0.25 * length * length)) / length
    const knee = [x, 0.5 * y + bend * dz, hip - 0.5 * dz + bend * y] as const
    part(
      [74, 47, 30],
      [
        [x, y + 0.055, foot, 0.066, 0.139],
        [x, y + 0.055, foot + 0.055, 0.072, 0.14],
        [x, y, foot + 0.14, 0.061, 0.071],
      ],
    )
    part(
      [40, 47, 55],
      [
        [x, y, foot + 0.106, 0.063, 0.075],
        [x, knee[1], knee[2], 0.081, 0.086],
        [x + sway, 0, hip, 0.098, 0.116],
      ],
    )
    const a = side * 0.22 + sway
    const elbow = -y * 0.49
    const shoulder = 0.053 - y * 0.085
    const wrist = [a + 0.04 * side, -y * 0.85 + 0.08, hip - 0.064 + 0.34 * y * y] as const
    part(
      [187, 125, 86],
      [
        [wrist[0], wrist[1] + 0.025, wrist[2] - 0.09, 0.046, 0.05],
        [wrist[0], wrist[1], wrist[2] + 0.026, 0.047, 0.055],
      ],
    )
    part(jacket, [
      [wrist[0], wrist[1], wrist[2], 0.057, 0.065],
      [a + 0.045 * side, elbow, hip + 0.19, 0.07, 0.08],
      [a, shoulder, hip + 0.49, 0.087, 0.092],
      [a, shoulder, hip + 0.56, 0, 0],
    ])
  }
  // Jacket, hair, cap and a two-tone hiking pack.
  part(jacket, [
    [sway, 0, hip - 0.04, 0.204, 0.148],
    [sway, 0.012, hip + 0.12, 0.18, 0.14],
    [sway, 0.054, hip + 0.455, 0.234, 0.163],
    [sway, 0.07, hip + 0.557, 0.185, 0.133],
    [sway, 0.07, hip + 0.588, 0, 0],
  ])
  part(
    [69, 44, 31],
    [
      [sway, 0.078, hip + 0.545, 0.078, 0.065],
      [sway, 0.092, hip + 0.65, 0.106, 0.109],
      [sway, 0.095, hip + 0.764, 0.099, 0.098],
    ],
  )
  part(
    [255, 177, 49],
    [
      // biome-ignore lint/suspicious/noApproximativeNumericConstant: metres, not a square root.
      [sway, 0.083, hip + 0.707, 0.118, 0.117],
      [sway, 0.083, hip + 0.761, 0.113, 0.115],
      [sway, 0.09, hip + 0.82, 0.074, 0.072],
      [sway, 0.09, hip + 0.844, 0, 0],
    ],
  )
  part(
    [201, 88, 23],
    [
      [sway, 0.08, hip + 0.706, 0.121, 0.123],
      [sway, 0.08, hip + 0.738, 0.122, 0.122],
    ],
  )
  part(
    [226, 102, 17],
    [
      [sway, 0, hip + 0.51, 0.14, 0.142],
      [sway, 0, hip + 0.592, 0.147, 0.133],
      [sway, 0.032, hip + 0.611, 0.105, 0.09],
    ],
  )
  for (const sign of [-1, 1]) {
    part(pack, [
      [sway + sign * 0.126, -0.083, hip + 0.373, 0.028, 0.039],
      [sway + sign * 0.163, -0.054, hip + 0.502, 0.027, 0.041],
      [sway + sign * 0.15, 0.02, hip + 0.565, 0.023, 0.04],
    ])
  }
  part(pack, [
    [sway, -0.149, hip + 0.035, 0.134, 0.096],
    [sway, -0.141, hip + 0.189, 0.163, 0.113],
    [sway, -0.099, hip + 0.482, 0.152, 0.119],
    [sway, -0.09, hip + 0.545, 0.108, 0.092],
    [sway, -0.09, hip + 0.562, 0, 0],
  ])
  part(
    [64, 97, 96],
    [
      [sway, -0.244, hip + 0.086, 0.119, 0.024],
      [sway, -0.232, hip + 0.281, 0.124, 0.047],
      [sway, -0.225, hip + 0.314, 0, 0],
    ],
  )
  part(
    [216, 197, 135],
    [
      [sway, -0.208, hip + 0.365, 0.097, 0.027],
      [sway, -0.204, hip + 0.39, 0.097, 0.027],
    ],
  )
  return { vertices: new Float32Array(vertices), indices: new Uint16Array(indices) }
}
