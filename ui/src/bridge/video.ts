import { linked, onBinary, post } from './client'

/** RGB pictures from the core: twelve bytes (sequence, width, height, channel) and the pixels. */
export const HEADER = 12
export const MAIN = 0
export const INSET = 1
/** The film of a flight that is being reviewed. */
export const REPLAY = 2

const VERTEX = `#version 300 es
out vec2 uv;
void main() {
  vec2 p = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
  uv = vec2(p.x, 1. - p.y);
  gl_Position = vec4(p * 2. - 1., 0, 1);
}`
const FRAGMENT = `#version 300 es
precision mediump float;
in vec2 uv;
uniform sampler2D picture;
out vec4 color;
void main() { color = vec4(texture(picture, uv).rgb, 1); }`

export function shader(gl: WebGL2RenderingContext, vertex: string, fragment: string): WebGLProgram {
  const program = gl.createProgram()
  for (const [kind, source] of [
    [gl.VERTEX_SHADER, vertex],
    [gl.FRAGMENT_SHADER, fragment],
  ] as const) {
    const part = gl.createShader(kind)
    if (!part) throw new Error('WebGL')
    gl.shaderSource(part, source)
    gl.compileShader(part)
    if (!gl.getShaderParameter(part, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(part) ?? 'WebGL')
    gl.attachShader(program, part)
  }
  gl.linkProgram(program)
  return program
}

/** Canvases of each channel: the core sends one picture, as large as the largest of them. */
const looking = new Map<number, Map<HTMLCanvasElement, [number, number]>>()
function look(channel: number, canvas: HTMLCanvasElement, size?: [number, number]) {
  const all = looking.get(channel) ?? new Map<HTMLCanvasElement, [number, number]>()
  looking.set(channel, all)
  if (size) all.set(canvas, size)
  else all.delete(canvas)
  const [w, h] = [...all.values()].reduce((a, b) => (b[0] > a[0] ? b : a), [0, 0])
  post({ t: 'see', ch: channel, w, h })
}

/**
 * Paints one channel on a canvas. The newest picture wins; the core waits for
 * the ack, and never sends more pixels than the canvas shows.
 */
export function playVideo(
  canvas: HTMLCanvasElement,
  channel: number,
  onSize: (w: number, h: number) => void,
) {
  const gl = canvas.getContext('webgl2', {
    alpha: false,
    antialias: false,
    depth: false,
    desynchronized: true,
  })
  if (!gl) throw new Error('WebGL')
  const program = shader(gl, VERTEX, FRAGMENT)
  let width = 0
  let height = 0
  const setUp = () => {
    gl.useProgram(program)
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture())
    for (const [key, value] of [
      [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
      [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
      [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
      [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
    ] as const)
      gl.texParameteri(gl.TEXTURE_2D, key, value)
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)
  }
  setUp()
  const measure = () => {
    const pixels = (length: number) => Math.round(length * devicePixelRatio)
    look(channel, canvas, [pixels(canvas.clientWidth), pixels(canvas.clientHeight)])
  }
  const size = new ResizeObserver(measure)
  size.observe(canvas)
  const again = linked.subscribe((on) => on && measure())
  const stop = onBinary((data) => {
    const head = new DataView(data, 0, HEADER)
    if (head.getUint8(8) !== channel) return
    const w = head.getUint16(4, true)
    const h = head.getUint16(6, true)
    const pixels = new Uint8Array(data, HEADER)
    if (w !== width || h !== height) {
      width = canvas.width = w
      height = canvas.height = h
      gl.viewport(0, 0, w, h)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGB8, w, h, 0, gl.RGB, gl.UNSIGNED_BYTE, pixels)
      onSize(w, h)
    } else {
      gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, gl.RGB, gl.UNSIGNED_BYTE, pixels)
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3)
    gl.flush()
    post({ t: 'ack', ch: channel, seq: head.getUint32(0, true) })
  })
  return () => {
    stop()
    again()
    size.disconnect()
    look(channel, canvas)
  }
}
