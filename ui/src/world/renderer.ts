import { shader } from '../bridge/video'
import { FAR, NEAR, sortTrees, sunMatrix, viewProjection } from './math'
import type { Assets } from './scene'
import { SHADERS } from './shaders'
import type { Pose } from './types'
import { WALKER_VERTICES, walkerMesh } from './walker'

/** The size of the picture the core asks back, and of the simulator's own camera. */
export const READBACK = [960, 540] as const
/** Type, padding and age ahead of the pixels. */
const HEADER = 8
const SHADOW = 2048
const SHADOW_HALF = 260
/** Leaf colour of holm oak, pine and scrub. */
const LEAVES: [number, number, number][] = [
  [84, 98, 46],
  [52, 80, 54],
  [96, 104, 58],
]
const GRASS_SIDE = 90
const GRASS_STEP = 0.62

type Gl = WebGL2RenderingContext

interface Mesh {
  vao: WebGLVertexArrayObject
  count: number
}

function program(gl: Gl, [vertex, fragment]: readonly [string, string]) {
  const made = shader(gl, vertex, fragment)
  if (!gl.getProgramParameter(made, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(made) ?? 'link')
  const found = new Map<string, WebGLUniformLocation | null>()
  const at = (name: string) => {
    if (!found.has(name)) found.set(name, gl.getUniformLocation(made, name))
    return found.get(name) ?? null
  }
  return { use: () => gl.useProgram(made), at }
}

function texture(gl: Gl, unit: number, filter: number) {
  const made = gl.createTexture()
  gl.activeTexture(gl.TEXTURE0 + unit)
  gl.bindTexture(gl.TEXTURE_2D, made)
  const settings: [number, number][] = [
    [gl.TEXTURE_MIN_FILTER, filter],
    [gl.TEXTURE_MAG_FILTER, filter === gl.NEAREST ? gl.NEAREST : gl.LINEAR],
    [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
    [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
  ]
  for (const [key, value] of settings) gl.texParameteri(gl.TEXTURE_2D, key, value)
  return made
}

function buffer(gl: Gl, target: number, data: BufferSource | number, usage: number = gl.STATIC_DRAW) {
  const made = gl.createBuffer()
  gl.bindBuffer(target, made)
  gl.bufferData(target, data as number, usage)
  return made
}

function attribute(gl: Gl, index: number, size: number, stride: number, offset: number, divisor = 0) {
  gl.enableVertexAttribArray(index)
  gl.vertexAttribPointer(index, size, gl.FLOAT, false, stride, offset)
  gl.vertexAttribDivisor(index, divisor)
}

/** Darkness under each crown, seen from above: what grounds a tree without a shadow map per blade. */
function canopy(trees: Assets['trees'], sun: Assets['sun']) {
  const side = 1024
  const board = document.createElement('canvas')
  board.width = board.height = side
  const draw = board.getContext('2d')
  if (!draw) throw new Error('2d')
  const metre = side / (2 * SHADOW_HALF)
  draw.fillStyle = '#000'
  draw.fillRect(0, 0, side, side)
  for (const { stand } of trees) {
    for (let i = 0; i < stand.length; i += 8) {
      const [e = 0, n = 0, , height = 0, crown = 0] = stand.subarray(i, i + 5)
      // Leaning away from the sun, as the shade it deepens does.
      const x = side / 2 + (e - sun[0] * height * 0.25) * metre
      const y = side / 2 + (n - sun[1] * height * 0.25) * metre
      const radius = Math.max(crown * 1.35 * metre, 1)
      const soft = draw.createRadialGradient(x, y, 0, x, y, radius)
      soft.addColorStop(0, 'rgba(255,255,255,0.85)')
      soft.addColorStop(0.55, 'rgba(255,255,255,0.55)')
      soft.addColorStop(1, 'rgba(255,255,255,0)')
      draw.fillStyle = soft
      draw.fillRect(x - radius, y - radius, radius * 2, radius * 2)
    }
  }
  return board
}

export function createRenderer(gl: Gl, assets: Assets) {
  const sky = program(gl, SHADERS.sky)
  const terrain = program(gl, SHADERS.terrain)
  const tree = program(gl, SHADERS.tree)
  const shade = program(gl, SHADERS.shadow)
  const grass = program(gl, SHADERS.grass)
  const walker = program(gl, SHADERS.walker)
  const empty = gl.createVertexArray()
  const { grid, sun } = assets
  const light = sunMatrix(sun, SHADOW_HALF)

  // Textures: 0 heights, 1 to 3 photos, 4 sun shadow, 5 crowns.
  texture(gl, 0, gl.NEAREST)
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R32F, grid.nx, grid.ny, 0, gl.RED, gl.FLOAT, grid.heights)
  const sharp = gl.getExtension('EXT_texture_filter_anisotropic')
  assets.photos.forEach((photo, level) => {
    texture(gl, 1 + level, gl.LINEAR_MIPMAP_LINEAR)
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB8, gl.RGB, gl.UNSIGNED_BYTE, photo.image)
    photo.image.close()
    gl.generateMipmap(gl.TEXTURE_2D)
    if (sharp) gl.texParameterf(gl.TEXTURE_2D, sharp.TEXTURE_MAX_ANISOTROPY_EXT, 8)
  })
  const shadow = texture(gl, 4, gl.NEAREST)
  gl.texStorage2D(gl.TEXTURE_2D, 1, gl.DEPTH_COMPONENT24, SHADOW, SHADOW)
  texture(gl, 5, gl.LINEAR)
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, canopy(assets.trees, sun))

  const rings = assets.rings.map((ring) => {
    const vao = gl.createVertexArray()
    gl.bindVertexArray(vao)
    buffer(gl, gl.ARRAY_BUFFER, ring.verts)
    attribute(gl, 0, 2, 8, 0)
    buffer(gl, gl.ELEMENT_ARRAY_BUFFER, ring.indices)
    return { vao, count: ring.indices.length, step: ring.step }
  })

  // Each mesh of each kind has its own list of where its trees stand.
  const kinds = assets.trees.map(({ crown, meshes, stand }) => ({
    crown,
    stand,
    lists: meshes.map(() => new Float32Array(stand.length)),
    meshes: meshes.map(({ verts, indices }) => {
      const vao = gl.createVertexArray()
      gl.bindVertexArray(vao)
      buffer(gl, gl.ARRAY_BUFFER, verts)
      attribute(gl, 0, 3, 32, 0)
      attribute(gl, 1, 3, 32, 12)
      attribute(gl, 2, 2, 32, 24)
      buffer(gl, gl.ELEMENT_ARRAY_BUFFER, indices)
      const places = buffer(gl, gl.ARRAY_BUFFER, stand.byteLength, gl.DYNAMIC_DRAW)
      attribute(gl, 3, 4, 32, 0, 1)
      attribute(gl, 4, 4, 32, 16, 1)
      return { vao, count: indices.length, places }
    }),
  }))

  const hiker: Mesh & { verts: WebGLBuffer | null; index: WebGLBuffer | null } = {
    vao: gl.createVertexArray(),
    count: 0,
    verts: null,
    index: null,
  }
  gl.bindVertexArray(hiker.vao)
  hiker.verts = buffer(gl, gl.ARRAY_BUFFER, WALKER_VERTICES * 24, gl.DYNAMIC_DRAW)
  attribute(gl, 0, 3, 24, 0)
  attribute(gl, 1, 3, 24, 12)
  hiker.index = buffer(gl, gl.ELEMENT_ARRAY_BUFFER, WALKER_VERTICES * 12, gl.DYNAMIC_DRAW)
  gl.bindVertexArray(null)

  // The sun does not move: its shadows are baked once.
  const bake = gl.createFramebuffer()
  gl.bindFramebuffer(gl.FRAMEBUFFER, bake)
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.TEXTURE_2D, shadow, 0)
  gl.drawBuffers([gl.NONE])
  gl.viewport(0, 0, SHADOW, SHADOW)
  gl.enable(gl.DEPTH_TEST)
  gl.clear(gl.DEPTH_BUFFER_BIT)
  shade.use()
  gl.uniformMatrix4fv(shade.at('u_vp'), false, light)
  for (const kind of kinds) {
    const near = kind.meshes[0]
    if (!near) continue
    gl.uniform2fv(shade.at('u_crown'), kind.crown)
    gl.bindVertexArray(near.vao)
    gl.bindBuffer(gl.ARRAY_BUFFER, near.places)
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, kind.stand)
    gl.drawElementsInstanced(gl.TRIANGLES, near.count, gl.UNSIGNED_INT, 0, kind.stand.length / 8)
  }
  gl.deleteFramebuffer(bake)

  const samples = Math.min(4, gl.getParameter(gl.MAX_SAMPLES))
  const [smooth, flat, small] = [gl.createFramebuffer(), gl.createFramebuffer(), gl.createFramebuffer()]
  const colour = gl.createRenderbuffer()
  const depth = gl.createRenderbuffer()
  const resolved = gl.createRenderbuffer()
  const reduced = gl.createRenderbuffer()
  function target(
    frame: WebGLFramebuffer | null,
    parts: [number, WebGLRenderbuffer | null, number, number, number, number][],
  ) {
    gl.bindFramebuffer(gl.FRAMEBUFFER, frame)
    for (const [where, store, format, w, h, many] of parts) {
      gl.bindRenderbuffer(gl.RENDERBUFFER, store)
      gl.renderbufferStorageMultisample(gl.RENDERBUFFER, many, format, w, h)
      gl.framebufferRenderbuffer(gl.FRAMEBUFFER, where, gl.RENDERBUFFER, store)
    }
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) throw new Error('framebuffer')
  }
  target(small, [[gl.COLOR_ATTACHMENT0, reduced, gl.RGBA8, READBACK[0], READBACK[1], 0]])
  let size = [0, 0]
  function resize(w: number, h: number) {
    if (size[0] === w && size[1] === h) return
    size = [w, h]
    target(smooth, [
      [gl.COLOR_ATTACHMENT0, colour, gl.RGBA8, w, h, samples],
      [gl.DEPTH_ATTACHMENT, depth, gl.DEPTH_COMPONENT24, w, h, samples],
    ])
    target(flat, [[gl.COLOR_ATTACHMENT0, resolved, gl.RGBA8, w, h, 0]])
  }

  const fades = [
    [0, 0, NEAR[0], NEAR[1]],
    [NEAR[0], NEAR[1], FAR[0], FAR[1]],
  ] as const

  /** Draws the scene from `pose` into the canvas, which must be `width` × `height`. */
  function draw(pose: Pose, width: number, height: number, hike: Pose['walker']) {
    resize(width, height)
    const aspect = width / height
    const vp = viewProjection(pose, aspect)
    gl.bindFramebuffer(gl.FRAMEBUFFER, smooth)
    gl.viewport(0, 0, width, height)
    gl.depthMask(true)
    gl.clear(gl.DEPTH_BUFFER_BIT)

    gl.disable(gl.DEPTH_TEST)
    gl.disable(gl.CULL_FACE)
    sky.use()
    gl.uniform3fv(sky.at('u_sun'), sun)
    gl.uniform3fv(sky.at('u_eye'), pose.at)
    gl.uniform3fv(sky.at('u_f'), pose.f)
    gl.uniform3f(sky.at('u_r'), pose.r[0] * pose.tan, pose.r[1] * pose.tan, pose.r[2] * pose.tan)
    const tall = pose.tan / aspect
    gl.uniform3f(sky.at('u_u'), pose.u[0] * tall, pose.u[1] * tall, pose.u[2] * tall)
    gl.bindVertexArray(empty)
    gl.drawArrays(gl.TRIANGLES, 0, 3)

    gl.enable(gl.DEPTH_TEST)
    const ground = (p: ReturnType<typeof program>) => {
      p.use()
      gl.uniformMatrix4fv(p.at('u_vp'), false, vp)
      gl.uniformMatrix4fv(p.at('u_light'), false, light)
      gl.uniform3fv(p.at('u_sun'), sun)
      gl.uniform3fv(p.at('u_eye'), pose.at)
      gl.uniform4f(p.at('u_grid'), grid.west, grid.south, grid.cell, 0)
      gl.uniform1i(p.at('u_heights'), 0)
      gl.uniform1i(p.at('u_shadow'), 4)
      gl.uniform1i(p.at('u_canopy'), 5)
      gl.uniform3fv(p.at('u_mean'), assets.mean)
      assets.photos.forEach((photo, level) => {
        gl.uniform1i(p.at(`u_ortho${level}`), 1 + level)
        gl.uniform4fv(p.at(`u_xform[${level}]`), photo.xform)
        gl.uniform2fv(p.at(`u_edge[${level}]`), photo.edge)
      })
    }

    ground(terrain)
    gl.uniform3fv(terrain.at('u_drone'), pose.drone)
    gl.uniform3f(terrain.at('u_walker'), hike?.[0] ?? 0, hike?.[1] ?? 0, hike ? 1 : 0)
    gl.enable(gl.CULL_FACE)
    rings.forEach((ring, i) => {
      // The outer rings yield to the inner ones where they overlap.
      if (i) gl.enable(gl.POLYGON_OFFSET_FILL)
      gl.polygonOffset(i, 1.5 * i)
      // Whole steps of the grid, so that vertices do not swim as the drone moves.
      gl.uniform2f(
        terrain.at('u_origin'),
        Math.round(pose.at[0] / ring.step) * ring.step,
        Math.round(pose.at[1] / ring.step) * ring.step,
      )
      gl.bindVertexArray(ring.vao)
      gl.drawElements(gl.TRIANGLES, ring.count, gl.UNSIGNED_INT, 0)
    })
    gl.disable(gl.POLYGON_OFFSET_FILL)
    gl.disable(gl.CULL_FACE)

    tree.use()
    gl.uniformMatrix4fv(tree.at('u_vp'), false, vp)
    gl.uniformMatrix4fv(tree.at('u_light'), false, light)
    gl.uniform3fv(tree.at('u_sun'), sun)
    gl.uniform3fv(tree.at('u_eye'), pose.at)
    gl.uniform1i(tree.at('u_shadow'), 4)
    kinds.forEach((kind, k) => {
      const [near, far] = kind.lists
      const leaf = LEAVES[k]
      if (!near || !far || !leaf) return
      const counts = sortTrees(kind.stand, pose.at, near, far)
      gl.uniform2fv(tree.at('u_crown'), kind.crown)
      gl.uniform3f(tree.at('u_leaf'), leaf[0] / 255, leaf[1] / 255, leaf[2] / 255)
      kind.meshes.forEach((mesh, level) => {
        const count = counts[level]
        const list = kind.lists[level]
        const fade = fades[level]
        if (!count || !list || !fade) return
        gl.uniform4fv(tree.at('u_fade'), fade)
        gl.bindVertexArray(mesh.vao)
        gl.bindBuffer(gl.ARRAY_BUFFER, mesh.places)
        gl.bufferSubData(gl.ARRAY_BUFFER, 0, list, 0, count * 8)
        gl.drawElementsInstanced(gl.TRIANGLES, mesh.count, gl.UNSIGNED_INT, 0, count)
      })
    })

    if (hike) {
      const mesh = walkerMesh(hike, grid, sun)
      walker.use()
      gl.uniformMatrix4fv(walker.at('u_vp'), false, vp)
      gl.uniform3fv(walker.at('u_sun'), sun)
      gl.uniform3fv(walker.at('u_eye'), pose.at)
      gl.bindVertexArray(hiker.vao)
      gl.bindBuffer(gl.ARRAY_BUFFER, hiker.verts)
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, mesh.vertices)
      gl.bufferSubData(gl.ELEMENT_ARRAY_BUFFER, 0, mesh.indices)
      gl.drawElements(gl.TRIANGLES, mesh.indices.length, gl.UNSIGNED_SHORT, 0)
    }

    // Too high to make out, tufts are not worth their vertices.
    if (pose.drone[2] < 45) {
      ground(grass)
      const ahead = (GRASS_SIDE * GRASS_STEP) / 4
      const snap = (i: 0 | 1) => Math.round((pose.at[i] + pose.f[i] * ahead) / GRASS_STEP) * GRASS_STEP
      gl.uniform2f(grass.at('u_origin'), snap(0), snap(1))
      gl.uniform1f(grass.at('u_step'), GRASS_STEP)
      gl.uniform1i(grass.at('u_side'), GRASS_SIDE)
      gl.bindVertexArray(empty)
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 9, GRASS_SIDE * GRASS_SIDE)
    }
    gl.bindVertexArray(null)

    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, smooth)
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, flat)
    gl.blitFramebuffer(0, 0, width, height, 0, 0, width, height, gl.COLOR_BUFFER_BIT, gl.NEAREST)
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, flat)
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, null)
    gl.blitFramebuffer(0, 0, width, height, 0, 0, width, height, gl.COLOR_BUFFER_BIT, gl.NEAREST)
  }

  // The pixels come back without stopping the drawing: asked for now, read when ready.
  const message = new Uint8Array(HEADER + READBACK[0] * READBACK[1] * 4)
  message[0] = 2
  const pixels = buffer(gl, gl.PIXEL_PACK_BUFFER, READBACK[0] * READBACK[1] * 4, gl.STREAM_READ)
  gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
  let pending: { sync: WebGLSync; at: number } | null = null

  /** Starts copying the picture just drawn. Not if one is still on its way. */
  function capture(now: number) {
    if (pending) return false
    const [w, h] = READBACK
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, flat)
    gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, small)
    // Upside down: the first row read is the top of the picture.
    const [width = 0, height = 0] = size
    gl.blitFramebuffer(0, 0, width, height, 0, h, w, 0, gl.COLOR_BUFFER_BIT, gl.LINEAR)
    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, small)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pixels)
    gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, 0)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    if (sync) pending = { sync, at: now }
    gl.flush()
    return true
  }

  /** The message for the core with the copy, once the card has finished it. */
  function collect(now: number) {
    if (!pending) return null
    const state = gl.clientWaitSync(pending.sync, 0, 0)
    if (state === gl.TIMEOUT_EXPIRED) return null
    const { sync, at } = pending
    pending = null
    gl.deleteSync(sync)
    if (state === gl.WAIT_FAILED) return null
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, pixels)
    gl.getBufferSubData(gl.PIXEL_PACK_BUFFER, 0, message, HEADER)
    gl.bindBuffer(gl.PIXEL_PACK_BUFFER, null)
    new DataView(message.buffer).setUint32(4, Math.max(0, Math.round(now - at)), true)
    return message
  }

  const card = gl.getExtension('WEBGL_debug_renderer_info')
  return {
    draw,
    capture,
    collect,
    card: String(gl.getParameter(card ? card.UNMASKED_RENDERER_WEBGL : gl.RENDERER)),
  }
}
