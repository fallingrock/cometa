import { type ReadonlySignal, type Signal, signal } from '@preact/signals'
import { useEffect } from 'preact/hooks'
import type { Slices } from './types'

/**
 * The link with the Rust core. Rust owns every fact and every rule: it pushes
 * named slices of state when they change, and answers commands. The page only
 * draws the slices and asks.
 */
type Reply = { ok: true; v: unknown } | { ok: false; e: string }

const store = new Map<string, Signal<unknown>>()
const waiting = new Map<number, (reply: Reply) => void>()
const subscribers = new Map<string, number>()
let socket: WebSocket | undefined
let sequence = 0

/** `false` while the core does not answer: the page covers itself and says so. */
export const linked = signal(false)
/** Cometa is closing: this page has to say so and never try to come back. */
export const leaving = signal(false)

/** One press of the gamepad inside the page. */
export type Nav = 'up' | 'down' | 'left' | 'right' | 'ok' | 'back'
let steer: ((way: Nav) => void) | undefined
export function onNav(sink: typeof steer) {
  steer = sink
}

function cell(name: string): Signal<unknown> {
  let found = store.get(name)
  if (!found) {
    found = signal(undefined)
    store.set(name, found)
  }
  return found
}

/** A slice the core always sends. Safe to read once the first state has arrived. */
export function slice<K extends keyof Slices>(name: K): ReadonlySignal<Slices[K]> {
  return cell(name) as unknown as ReadonlySignal<Slices[K]>
}

/** A heavier slice the core only computes while a screen shows it. */
export function useSlice<K extends keyof Slices>(name: K): Slices[K] | undefined {
  useEffect(() => {
    subscribe(name, 1)
    return () => subscribe(name, -1)
  }, [name])
  return cell(name).value as Slices[K] | undefined
}

function subscribe(name: string, change: 1 | -1) {
  const count = (subscribers.get(name) ?? 0) + change
  if (count > 0) subscribers.set(name, count)
  else subscribers.delete(name)
  if ((change === 1 && count === 1) || count === 0) post({ t: 'sub', k: [...subscribers.keys()] })
}

export function setSlice<K extends keyof Slices>(name: K, value: Slices[K]) {
  cell(name).value = value
}

let standIn: ((name: string, args: Record<string, unknown>) => unknown) | undefined
/** Development without a core: every command goes to this function. */
export function setStandIn(answer: typeof standIn) {
  standIn = answer
  linked.value = true
}

export function post(message: object) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(message))
}

/** Asks the core to do something. Rejects with a message ready to show. */
export function call<T = unknown>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (standIn) return Promise.resolve(standIn(name, args) as T)
  return new Promise((resolve, reject) => {
    if (socket?.readyState !== WebSocket.OPEN) {
      reject(new Error('offline'))
      return
    }
    const id = ++sequence
    waiting.set(id, (reply) => (reply.ok ? resolve(reply.v as T) : reject(new Error(reply.e))))
    post({ t: 'c', id, n: name, a: args })
  })
}

/** Same as `call`, for buttons: the core already tells the pilot why it said no. */
export function ask(name: string, args: Record<string, unknown> = {}) {
  call(name, args).catch((error) => console.warn(name, error.message))
}

const frameSinks = new Set<(data: ArrayBuffer) => void>()
export function onBinary(sink: (data: ArrayBuffer) => void) {
  frameSinks.add(sink)
  return () => frameSinks.delete(sink)
}
export function feed(data: ArrayBuffer) {
  for (const sink of frameSinks) sink(data)
}
export function postBinary(data: ArrayBuffer | Uint8Array<ArrayBuffer>) {
  if (socket?.readyState === WebSocket.OPEN) socket.send(data)
}

/** Resolves with the first complete state, then keeps the link alive for good. */
export function connect(): Promise<void> {
  return new Promise((ready) => {
    const open = () => {
      const ws = new WebSocket(new URL('ws', document.baseURI.replace(/^http/, 'ws')))
      ws.binaryType = 'arraybuffer'
      socket = ws
      ws.onopen = () => post({ t: 'sub', k: [...subscribers.keys()] })
      ws.onmessage = ({ data }) => {
        if (typeof data !== 'string') {
          feed(data)
          return
        }
        const message = JSON.parse(data)
        if (message.t === 's') {
          cell(message.k).value = message.v
        } else if (message.t === 'r') {
          waiting.get(message.id)?.(message)
          waiting.delete(message.id)
        } else if (message.t === 'nav') {
          steer?.(message.d)
        } else if (message.t === 'ready') {
          linked.value = true
          ready()
        } else if (message.t === 'bye') {
          leaving.value = true
        }
      }
      ws.onclose = ({ code }) => {
        linked.value = false
        for (const settle of waiting.values()) settle({ ok: false, e: 'offline' })
        waiting.clear()
        // 4001: another window took over. Two pages must never fly at once.
        if (code !== 4001 && !leaving.value) setTimeout(open, 250)
      }
    }
    open()
  })
}
