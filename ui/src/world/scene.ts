import type { Grid } from './math'
import type { Vec } from './types'

/** The file of `crates/cometa/src/app/world/scene.rs`: a JSON header and the arrays it points into. */
export interface Assets {
  grid: Grid
  rings: { step: number; verts: Float32Array<ArrayBuffer>; indices: Uint32Array<ArrayBuffer> }[]
  trees: {
    crown: [number, number]
    /** Near and far mesh. */
    meshes: { verts: Float32Array<ArrayBuffer>; indices: Uint32Array<ArrayBuffer> }[]
    stand: Float32Array<ArrayBuffer>
  }[]
  photos: { image: ImageBitmap; xform: number[]; edge: number[] }[]
  mean: Vec
  sun: Vec
}

interface Slot {
  at: number
  len: number
}

export function unpack(file: ArrayBuffer) {
  const length = new DataView(file).getUint32(0, true)
  const head = JSON.parse(new TextDecoder().decode(new Uint8Array(file, 4, length)))
  const data = 4 + length
  const floats = ({ at, len }: Slot) => new Float32Array(file, data + at, len)
  const ints = ({ at, len }: Slot) => new Uint32Array(file, data + at, len)
  return {
    grid: { ...head.grid, heights: floats(head.grid.heights) } as Grid,
    rings: head.rings.map((r: { step: number; verts: Slot; indices: Slot }) => ({
      step: r.step,
      verts: floats(r.verts),
      indices: ints(r.indices),
    })) as Assets['rings'],
    trees: head.trees.map(
      (t: { crown: [number, number]; stand: Slot; meshes: { verts: Slot; indices: Slot }[] }) => ({
        crown: t.crown,
        stand: floats(t.stand),
        meshes: t.meshes.map((m) => ({ verts: floats(m.verts), indices: ints(m.indices) })),
      }),
    ) as Assets['trees'],
    ortho: head.ortho as { xform: number[]; fade: number[] }[],
    mean: head.mean as Vec,
    sun: head.sun as Vec,
  }
}

export async function load(version: string): Promise<Assets> {
  const get = async (file: string) => {
    const reply = await fetch(new URL(`scene/${version}/${file}`, document.baseURI))
    if (!reply.ok) throw new Error(`${file}: ${reply.status}`)
    return reply
  }
  const { ortho, ...scene } = unpack(await (await get('scene.bin')).arrayBuffer())
  const photos = await Promise.all(
    ortho.map(async ({ xform, fade }, level) => ({
      image: await createImageBitmap(await (await get(`ortho${level}.jpg`)).blob()),
      xform,
      edge: fade,
    })),
  )
  return { ...scene, photos }
}
