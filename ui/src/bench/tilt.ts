/** The attitude of the board as CSS 3D. x is its right, y its back, z comes out of its top. */

type Row = [number, number, number]
export type Matrix = [Row, Row, Row]

const sin = (deg: number) => Math.sin((deg * Math.PI) / 180)
const cos = (deg: number) => Math.cos((deg * Math.PI) / 180)

function dot(a: Matrix, b: Matrix): Matrix {
  const [u, v, w] = b
  const row = ([x, y, z]: Row): Row => [
    x * u[0] + y * v[0] + z * w[0],
    x * u[1] + y * v[1] + z * w[1],
    x * u[2] + y * v[2] + z * w[2],
  ]
  return [row(a[0]), row(a[1]), row(a[2])]
}

/** Roll: right side down. Pitch: nose up. Turn: clockwise seen from above. */
export function attitude(roll: number, pitch: number, turn: number): Matrix {
  const yaw: Matrix = [
    [cos(turn), -sin(turn), 0],
    [sin(turn), cos(turn), 0],
    [0, 0, 1],
  ]
  const nose: Matrix = [
    [1, 0, 0],
    [0, cos(pitch), sin(pitch)],
    [0, -sin(pitch), cos(pitch)],
  ]
  const side: Matrix = [
    [cos(roll), 0, sin(roll)],
    [0, 1, 0],
    [-sin(roll), 0, cos(roll)],
  ]
  return dot(dot(yaw, nose), side)
}

export function css(m: Matrix): string {
  const columns = m[0].map((_, j) => `${m[0][j]},${m[1][j]},${m[2][j]},0`)
  return `matrix3d(${columns.join(',')},0,0,0,1)`
}
