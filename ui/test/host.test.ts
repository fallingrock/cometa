import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Pose } from '../src/world/types'

/** A screen without a browser: its clock only moves when a test says so. */
const at = vi.hoisted(() => ({
  scene: { version: '1', quality: 1, readback: false, fast: false, rest: 0 },
  pose: null as Pose | null,
  size: '',
  now: 0,
  copying: -1,
  draws: [] as number[],
  pictures: [] as number[],
}))
vi.mock('../src/bridge/client', () => ({
  slice: (name: 'scene' | 'pose') => ({ peek: () => at[name] }),
  postBinary: (message: Uint8Array) => {
    if (message[0] === 2) return void at.pictures.push(at.now)
    const { state, w, h } = JSON.parse(new TextDecoder().decode(message.subarray(1)))
    if (state === 'on') at.size = `${w}x${h}`
  },
}))
vi.mock('../src/world/scene', () => ({ load: async () => ({}) }))
/** The card copies one picture at a time, and has it ready on the next turn. */
vi.mock('../src/world/renderer', () => ({
  READBACK: [960, 540],
  createRenderer: () => ({
    draw: () => at.draws.push(at.now),
    capture() {
      if (at.copying >= 0) return false
      at.copying = at.now
      return true
    },
    collect() {
      if (at.copying < 0 || at.copying === at.now) return null
      at.copying = -1
      return new Uint8Array([2])
    },
  }),
}))

const element = () =>
  ({
    style: {},
    dataset: {},
    classList: { toggle() {} },
    clientWidth: 1920,
    clientHeight: 1080,
    setAttribute() {},
    addEventListener() {},
    append() {},
    remove() {},
    getContext: () => ({ isContextLost: () => false }),
  }) as unknown as HTMLElement

/** Milliseconds that the card takes for a picture, at a moment. */
const idle = (_now: number) => 0

/**
 * Flies for 20 s on a screen of `hz`, whose clock trembles half a millisecond, with a card as
 * busy as `card` says. As a browser does, it gives no turn with two pictures still to paint.
 */
async function fly(hz: number, rest: number, { card = idle, readback = false } = {}) {
  let turn: FrameRequestCallback = () => {}
  vi.stubGlobal('devicePixelRatio', 1)
  vi.stubGlobal('document', { createElement: element, addEventListener() {} })
  vi.stubGlobal('requestAnimationFrame', (next: FrameRequestCallback) => {
    turn = next
    return 1
  })
  vi.resetModules()
  at.scene = { ...at.scene, rest, readback }
  at.draws = []
  at.pictures = []
  at.copying = -1
  const { show } = await import('../src/world/host')
  show(element())
  const painting: number[] = []
  for (let i = 1; i <= hz * 20; i++) {
    const now = 1000 + (i * 1000) / hz
    while ((painting[0] ?? Infinity) <= now) painting.shift()
    if (painting.length > 1) continue
    const drawn = at.draws.length
    at.now = now + ((i * 7) % 11) / 10 - 0.5
    at.pose = {
      at: [i, 0, 9],
      f: [0, 1, 0],
      r: [1, 0, 0],
      u: [0, 0, 1],
      tan: 1,
      drone: [i, 0, 9],
      walker: null,
    }
    turn(at.now)
    if (at.draws.length > drawn) painting.push(Math.max(now, painting.at(-1) ?? 0) + card(now))
    // The world loads between two turns.
    await Promise.resolve()
  }
  return { size: at.size, pictures: at.pictures, draws: at.draws }
}

/** A Legion Go says 144 Hz, and its window gets 133. */
const SCREENS = [60, 75, 90, 120, 133, 144, 165, 240]
/** Maximum, Balanced and Saver, as `Performance::picture_ms` has them. */
const RESTS = [0, 14, 19.5]

/** The shortest and longest wait between two moments. */
function spread(moments: number[]) {
  const gaps = moments.slice(1).map((t, i) => t - (moments[i] as number))
  return Math.max(...gaps) - Math.min(...gaps)
}

describe('the canvas of the simulator', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('draws one of every so many turns, always as many', async () => {
    const turns = async (hz: number, card = idle) => {
      const all: number[] = []
      for (const rest of RESTS) {
        const { draws } = await fly(hz, rest, { card })
        // It takes a moment to know the screen.
        const steady = draws.filter((t) => t > 5000)
        if (card === idle) expect(spread(steady), `${hz} Hz, ${rest} ms`).toBeLessThan(3)
        all.push(Math.round((hz * 16) / steady.length))
      }
      return all
    }
    expect(await turns(60)).toEqual([1, 1, 1])
    expect(await turns(75)).toEqual([1, 1, 1])
    expect(await turns(90)).toEqual([1, 1, 2])
    expect(await turns(120)).toEqual([1, 2, 2])
    expect(await turns(133)).toEqual([1, 2, 3])
    expect(await turns(144)).toEqual([1, 2, 3])
    expect(await turns(165)).toEqual([1, 2, 3])
    expect(await turns(240)).toEqual([1, 3, 5])
    // A card that cannot follow the screen gets its rest too, also after a hard moment.
    expect(await turns(133, (now) => (now < 4000 ? 30 : 11))).toEqual([1, 2, 3])
  })

  it('keeps its resolution when it rests to save power', async () => {
    for (const hz of SCREENS)
      for (const rest of RESTS)
        expect([hz, rest, (await fly(hz, rest)).size]).toEqual([hz, rest, '1920x1080'])
  })

  it('lowers it when the computer is slow, whatever it rests', async () => {
    for (const rest of RESTS) {
      expect([rest, (await fly(60, rest, { card: () => 30 })).size]).toEqual([rest, '960x540'])
      expect([rest, (await fly(144, rest, { card: () => 24 })).size]).toEqual([rest, '960x540'])
    }
  })

  it('gives the core 30 pictures a second on any screen', async () => {
    for (const hz of SCREENS)
      for (const rest of RESTS) {
        const { pictures } = await fly(hz, rest, { readback: true })
        expect([hz, rest, Math.round(pictures.length / 20)]).toEqual([hz, rest, 30])
      }
    const { pictures } = await fly(60, 0, { readback: true })
    expect(spread(pictures), 'evenly on the usual one').toBeLessThan(5)
  })
})
