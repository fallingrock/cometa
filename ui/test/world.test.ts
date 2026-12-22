import { describe, expect, it } from 'vitest'
import { between, governor, groundHeight, pictureSize, project, sortTrees } from '../src/world/math'
import type { Pose, Vec } from '../src/world/types'
import cases from './camera.json'

const pose = (at: Vec, f: Vec = [0, 1, 0]): Pose => ({
  at,
  f,
  r: [1, 0, 0],
  u: [0, 0, 1],
  tan: 1,
  drone: at,
  walker: null,
})

describe('the camera of the scene', () => {
  it('puts the points of the core where the core does, to the pixel', () => {
    for (const { pose: camera, point, x, y } of cases) {
      const [px, py] = project(camera as Parameters<typeof project>[0], point as Vec, 16 / 9) ?? [-1, -1]
      expect(px * 960).toBeCloseTo(x * 960, 0)
      expect(py * 540).toBeCloseTo(y * 540, 0)
    }
  })

  it('has nothing behind it', () => {
    expect(project(pose([0, 0, 1]), [0, -5, 1], 16 / 9)).toBeNull()
  })

  it('moves between two poses without passing the newer one', () => {
    const [a, b] = [pose([0, 0, 1]), pose([2, 0, 1])]
    expect(between(a, b, 0.5).at).toEqual([1, 0, 1])
    expect(between(a, b, 3)).toBe(b)
    expect(between(a, pose([80, 0, 1]), 0.5).at).toEqual([80, 0, 1])
  })
})

describe('the scene', () => {
  it('draws near trees in detail, far ones plainly, both in between and none beyond', () => {
    const stand = new Float32Array(
      [10, 0, 90, 0, 150, 0, 400, 0].flatMap((e, i) => (i % 2 ? [] : [e, 0, 0, 5, 2, 0.2, 0, 0])),
    )
    const near = new Float32Array(stand.length)
    const far = new Float32Array(stand.length)
    expect(sortTrees(stand, [0, 0, 2], near, far)).toEqual([2, 2])
    expect([near[0], near[8], far[0], far[8]]).toEqual([10, 90, 90, 150])
  })

  it('reads the ground between the points of the grid and holds its edges', () => {
    const grid = { nx: 2, ny: 2, cell: 10, west: 0, south: 0, heights: new Float32Array([0, 2, 4, 6]) }
    expect(groundHeight(grid, 5, 5)).toBe(3)
    expect(groundHeight(grid, -100, 0)).toBe(0)
    expect(groundHeight(grid, 100, 100)).toBe(6)
  })

  it('draws the pixels of the screen, scaled by the quality, up to 1080p', () => {
    expect(pictureSize(800, 450, 2, 1)).toEqual([1600, 900])
    expect(pictureSize(800, 450, 2, 0.5)).toEqual([800, 450])
    expect(pictureSize(1600, 900, 2, 1)).toEqual([1920, 1080])
    expect(pictureSize(0, 0, 2, 1)).toEqual([320, 180])
  })

  it('lowers the resolution of a slow computer and raises it back only after a while', () => {
    const adapt = governor()
    const run = (ms: number, frames: number) =>
      Array.from({ length: frames }, () => adapt(ms)).at(-1) as number
    expect(run(16.7, 900)).toBe(1)
    const low = run(33, 90)
    expect(low).toBeLessThan(1)
    expect(run(16.7, 90 * 10)).toBe(low)
    expect(run(16.7, 90 * 30)).toBe(1)
    expect(run(50, 900)).toBe(0.5)
  })
})
