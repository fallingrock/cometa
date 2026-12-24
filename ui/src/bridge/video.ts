import { linked, onBinary, post } from './client'

/** Pictures from the core: twelve bytes (sequence, width, height, channel, matrix, full range) and RGB or, with a matrix, the planes of the decoder. */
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
precision highp float;
in vec2 uv;
uniform sampler2D picture;
uniform sampler2D chroma;
uniform vec3 levels;
uniform vec3 weights;
out vec4 color;
void main() {
  color.a = 1.;
  if (weights == vec3(0)) {
    // RGB. No graphics card has textures of three bytes, and the browser converts
    // them one pixel at a time: here each pixel is three texels.
    ivec2 at = ivec2(uv * vec2(textureSize(picture, 0) / ivec2(3, 1))) * ivec2(3, 1);
    color.r = texelFetch(picture, at, 0).r;
    color.g = texelFetch(picture, at + ivec2(1, 0), 0).r;
    color.b = texelFetch(picture, at + ivec2(2, 0), 0).r;
    return;
  }
  // Luma of every pixel, and chroma of every four: that of the left column.
  float y = (texture(picture, uv).r - levels.x) * levels.y;
  vec2 left = vec2(.25 / float(textureSize(chroma, 0).x), 0);
  vec2 c = (texture(chroma, uv + left).rg - 128. / 255.) * levels.z;
  color.r = y + 2. * (1. - weights.r) * c.y;
  color.b = y + 2. * (1. - weights.b) * c.x;
  color.g = (y - weights.r * color.r - weights.b * color.b) / weights.g;
}`
/** Share of red, green and blue in the luma, by matrix code (H.273). Nothing for RGB. */
export function weights(matrix: number) {
  if (!matrix) return [0, 0, 0]
  if (matrix === 1) return [0.2126, 0.7152, 0.0722] // BT.709
  if (matrix === 9) return [0.2627, 0.678, 0.0593] // BT.2020
  return [0.299, 0.587, 0.114] // BT.601
}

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
  const at = (name: string) => gl.getUniformLocation(program, name)
  let shape = ''
  const setUp = () => {
    gl.useProgram(program)
    gl.uniform1i(at('chroma'), 1)
    for (const unit of [gl.TEXTURE0, gl.TEXTURE1]) {
      gl.activeTexture(unit)
      gl.bindTexture(gl.TEXTURE_2D, gl.createTexture())
      for (const [key, value] of [
        [gl.TEXTURE_MIN_FILTER, gl.LINEAR],
        [gl.TEXTURE_MAG_FILTER, gl.LINEAR],
        [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE],
        [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE],
      ] as const)
        gl.texParameteri(gl.TEXTURE_2D, key, value)
    }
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
    const matrix = head.getUint8(9)
    const full = head.getUint8(10)
    const pixels = new Uint8Array(data, HEADER)
    const next = `${w} ${h} ${matrix} ${full}`
    const same = next === shape
    shape = next
    if (!same) {
      canvas.width = w
      canvas.height = h
      gl.viewport(0, 0, w, h)
      gl.uniform3fv(at('weights'), weights(matrix))
      gl.uniform3fv(at('levels'), full ? [0, 1, 1] : [16 / 255, 255 / 219, 255 / 224])
      onSize(w, h)
    }
    const fill = (unit: number, inner: number, format: number, w: number, h: number, bytes: Uint8Array) => {
      gl.activeTexture(unit)
      if (same) gl.texSubImage2D(gl.TEXTURE_2D, 0, 0, 0, w, h, format, gl.UNSIGNED_BYTE, bytes)
      else gl.texImage2D(gl.TEXTURE_2D, 0, inner, w, h, 0, format, gl.UNSIGNED_BYTE, bytes)
    }
    fill(gl.TEXTURE0, gl.R8, gl.RED, matrix ? w : w * 3, h, pixels)
    if (matrix) fill(gl.TEXTURE1, gl.RG8, gl.RG, w / 2, h / 2, pixels.subarray(w * h))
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
