import { postBinary, slice } from '../bridge/client'
import { between, governor, pictureSize } from './math'
import { createRenderer, READBACK } from './renderer'
import { load } from './scene'
import type { Pose, Scene } from './types'

/**
 * One canvas for the whole application: it moves between the cockpit and the
 * pages without loading anything again, and whoever showed it before keeps a
 * copy. It draws while it is on screen and tells the core so; when it cannot,
 * the core paints instead.
 */

/** How often the core hears that the page is drawing. */
const REPORT_MS = 250
const RETRY_MS = 10_000
/** The core gets 30 pictures a second on average: few screens give a turn every thirtieth. */
const PICTURE_MS = 1000 / 30
/** Without anyone to show it to, the world is let go: it takes 200 MB. */
const UNUSED_MS = 30_000
const RELEASED = 'released'

const canvas = document.createElement('canvas')
canvas.className = 'invisible block h-full w-full'
canvas.setAttribute('aria-hidden', 'true')

type Renderer = ReturnType<typeof createRenderer>
let renderer: Renderer | null = null
let gl: WebGL2RenderingContext | null = null
let failed = ''
let loading = false

/** Everyone showing the world. The last one has the canvas; the others, their copy. */
const hosts: { box: HTMLElement; copy: HTMLCanvasElement }[] = []
let frame = 0
let unused = 0

let older: { pose: Pose; at: number } | null = null
let newer: { pose: Pose; at: number } | null = null
let drawn = ''
/** When the core is owed its next picture. */
let due = 0
let reported = 0
/**
 * Usual time between two turns of the screen, and whether the last one drew. It starts below
 * that of any screen: resting too much is what shows how long they are.
 */
let turn = 4
let drew = false
let lastTurn = 0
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

/** Shows or hides every picture of the world: hidden, the one of the core is seen. */
function reveal(on: boolean) {
  canvas.classList.toggle('invisible', !on)
  for (const { copy } of hosts) copy.classList.toggle('invisible', !on)
}

/** What has just been drawn, for the small ones. Only valid in the turn that drew it. */
function mirror() {
  for (const { box, copy } of hosts) {
    if (!copy.isConnected) continue
    const [width, height] = pictureSize(box.clientWidth, box.clientHeight, devicePixelRatio, 1)
    if (copy.width !== width || copy.height !== height) {
      copy.width = width
      copy.height = height
    }
    copy.getContext('2d', { alpha: false })?.drawImage(canvas, 0, 0, width, height)
  }
}

function fail(why: unknown, retry = true) {
  failed = String(why instanceof Error ? why.message : why).slice(0, 200)
  renderer = null
  reveal(false)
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
  if (failed !== RELEASED) fail('context lost', false)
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
  // How long this turn took to come. Leaving some alone is not being slow.
  const wait = now - lastTurn
  lastTurn = now
  // A busy card delays the turn after a picture: that one only counts if it is far too early.
  if (wait < 100 && (!drew || wait < turn * 0.75)) turn += (wait - turn) / 20
  drew = false
  const scene = slice('scene').peek()
  if (!scene) {
    older = newer = null
    reveal(false)
    return
  }
  // Also on the turns left alone: the next picture has no room until this one is out.
  const picture = scene.readback && renderer?.collect(performance.now())
  if (picture) postBinary(picture)
  // The flight goes at 60: drawing every refresh of a fast screen only takes more power.
  // It leaves alone as many as come closest to the rest, with half a turn to spare: they tremble.
  if (lastTick && now - lastTick < (Math.round(scene.rest / turn) - 0.5) * turn) return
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
  const host = hosts.at(-1)?.box
  if (!host?.clientWidth) return

  // A moment behind the core, between its last two poses: smooth, never ahead.
  const span = older ? newer.at - older.at : 0
  const t = span > 0 && span < 200 ? (now - newer.at) / span : 1
  const view = older ? between(older.pose, newer.pose, t) : newer.pose

  // A recording goes on with the menu open: it must not become the picture of its corner.
  const grow = scene.readback ? Math.max(1, READBACK[0] / host.clientWidth / devicePixelRatio) : 1
  const [width, height] = pictureSize(
    host.clientWidth * grow,
    host.clientHeight * grow,
    devicePixelRatio,
    scene.quality * factor,
  )
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width
    canvas.height = height
    drawn = ''
  }
  canvas.style.imageRendering = scene.fast ? 'pixelated' : 'auto'

  // A little early is on time: the turns of a screen tremble.
  const wanted = scene.readback && now >= due - 3
  const look = JSON.stringify(view)
  if (look !== drawn || wanted) {
    try {
      renderer.draw(view, width, height, view.walker)
      drew = true
      mirror()
      if (wanted && renderer.capture(now)) due = (now - due < PICTURE_MS ? due : now) + PICTURE_MS
    } catch (error) {
      fail(error)
      return
    }
    // Only drawn frames say whether the computer keeps up.
    if (look !== drawn && interval > 0 && interval < 250) {
      factor = adapt(wait)
      intervals.push(Math.round(interval * 100) / 100)
    }
    drawn = look
    reveal(true)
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

/** The last one gets the canvas and the rest their copy, drawn again at once. */
function settle() {
  for (const { box, copy } of hosts.slice(0, -1)) box.append(copy)
  const last = hosts.at(-1)
  if (last) {
    last.copy.remove()
    last.box.append(canvas)
  } else canvas.remove()
  drawn = ''
  lastTick = 0
}

/** Losing the context frees its pictures. It comes back empty, for the next time. */
function release() {
  const context = gl?.getExtension('WEBGL_lose_context')
  if (!context) return
  failed = RELEASED
  renderer = null
  reveal(false)
  context.loseContext()
  setTimeout(() => context.restoreContext(), 1000)
}

/** Shows the world inside `box` until the function it returns is called. */
export function show(box: HTMLElement) {
  const copy = document.createElement('canvas')
  copy.className = canvas.className
  copy.setAttribute('aria-hidden', 'true')
  const host = { box, copy }
  hosts.push(host)
  clearTimeout(unused)
  settle()
  if (!frame) frame = requestAnimationFrame(tick)
  return () => {
    hosts.splice(hosts.indexOf(host), 1)
    copy.remove()
    settle()
    if (hosts.length) return
    cancelAnimationFrame(frame)
    frame = 0
    unused = setTimeout(release, UNUSED_MS)
  }
}
