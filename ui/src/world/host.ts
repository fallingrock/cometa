import { postBinary, slice } from '../bridge/client'
import { between, governor, pictureSize } from './math'
import { createRenderer } from './renderer'
import { load } from './scene'
import type { Pose, Scene } from './types'

/**
 * One canvas for the whole application: it moves between the cockpit and the
 * small one of the menu without loading anything again. It draws while it is on
 * screen and tells the core so; when it cannot, the core paints instead.
 */

/** How often the core hears that the page is drawing. */
const REPORT_MS = 250
const RETRY_MS = 10_000

const canvas = document.createElement('canvas')
canvas.className = 'invisible block h-full w-full'
canvas.setAttribute('aria-hidden', 'true')

type Renderer = ReturnType<typeof createRenderer>
let renderer: Renderer | null = null
let gl: WebGL2RenderingContext | null = null
let failed = ''
let loading = false

const hosts: HTMLElement[] = []
let frame = 0

let older: { pose: Pose; at: number } | null = null
let newer: { pose: Pose; at: number } | null = null
let drawn = ''
let captured = 0
let reported = 0
let lastTick = 0
let intervals: number[] = []
let ticks = 0
const adapt = governor()
let factor = 1

const encoder = new TextEncoder()
function say(report: Record<string, unknown>) {
  const json = encoder.encode(JSON.stringify(report))
  const message = new Uint8Array(json.length + 1)
  message[0] = 1
  message.set(json, 1)
  postBinary(message)
}

function fail(why: unknown, retry = true) {
  failed = String(why instanceof Error ? why.message : why).slice(0, 200)
  renderer = null
  canvas.classList.add('invisible')
  say({ state: 'off', why: failed })
  console.warn('world', failed)
  if (retry)
    setTimeout(() => {
      failed = ''
    }, RETRY_MS)
}

async function prepare(scene: Scene) {
  loading = true
  say({ state: 'loading' })
  try {
    gl ??= canvas.getContext('webgl2', {
      alpha: false,
      antialias: false,
      depth: false,
      powerPreference: 'high-performance',
    })
    if (!gl) throw new Error('WebGL 2')
    const assets = await load(scene.version)
    if (gl.isContextLost()) throw new Error('context lost')
    renderer = createRenderer(gl, assets)
    drawn = ''
  } catch (error) {
    fail(error)
  }
  loading = false
}

canvas.addEventListener('webglcontextlost', (event) => {
  // Asks the browser to give the context back.
  event.preventDefault()
  fail('context lost', false)
})
canvas.addEventListener('webglcontextrestored', () => {
  failed = ''
})

document.addEventListener('visibilitychange', () => {
  // Nothing is drawn while hidden: the core takes over if it needs pictures.
  if (document.hidden && hosts.length) say({ state: 'off', why: 'hidden' })
})

function tick(now: number) {
  frame = requestAnimationFrame(tick)
  const scene = slice('scene').peek()
  if (!scene) {
    older = newer = null
    canvas.classList.add('invisible')
    return
  }
  if (!renderer) {
    if (!loading && !failed) void prepare(scene)
    if (now - reported >= REPORT_MS) {
      reported = now
      say(failed ? { state: 'off', why: failed } : { state: 'loading' })
    }
    return
  }
  const pose = slice('pose').peek()
  if (!pose) return
  if (newer?.pose !== pose) {
    older = newer
    newer = { pose, at: now }
  }
  const interval = lastTick ? now - lastTick : 0
  lastTick = now
  const host = hosts.at(-1)
  if (!host?.clientWidth) return

  // A moment behind the core, between its last two poses: smooth, never ahead.
  const span = older ? newer.at - older.at : 0
  const t = span > 0 && span < 200 ? (now - newer.at) / span : 1
  const view = older ? between(older.pose, newer.pose, t) : newer.pose

  const [width, height] = pictureSize(
    host.clientWidth,
    host.clientHeight,
    devicePixelRatio,
    scene.quality * factor,
  )
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width
    canvas.height = height
    drawn = ''
  }
  canvas.style.imageRendering = scene.fast ? 'pixelated' : 'auto'

  const wanted = scene.readback && now - captured >= 33
  const look = JSON.stringify(view)
  if (look !== drawn || wanted) {
    try {
      renderer.draw(view, width, height, view.walker)
      if (wanted) {
        captured = now
        renderer.capture(now)
      }
    } catch (error) {
      fail(error)
      return
    }
    // Only drawn frames say whether the computer keeps up.
    if (look !== drawn && interval > 0 && interval < 250) {
      factor = adapt(interval)
      intervals.push(Math.round(interval * 100) / 100)
    }
    drawn = look
    canvas.classList.remove('invisible')
  }
  if (scene.readback) {
    const picture = renderer.collect(performance.now())
    if (picture) postBinary(picture)
  }

  ticks++
  if (now - reported >= REPORT_MS) {
    const fps = reported ? (ticks * 1000) / (now - reported) : 0
    reported = now
    ticks = 0
    canvas.dataset.fps = fps.toFixed(0)
    canvas.dataset.size = `${width}x${height}`
    say({ state: 'on', w: width, h: height, fps, gpu: renderer.card, ms: intervals })
    intervals = []
  }
}

/** Shows the world inside `host`. The latest host has the canvas. */
export function show(host: HTMLElement) {
  hosts.push(host)
  host.append(canvas)
  drawn = ''
  lastTick = 0
  if (!frame) frame = requestAnimationFrame(tick)
  return () => {
    hosts.splice(hosts.lastIndexOf(host), 1)
    const back = hosts.at(-1)
    if (back) back.append(canvas)
    else {
      cancelAnimationFrame(frame)
      frame = 0
      canvas.remove()
    }
  }
}
