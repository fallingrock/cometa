// Screenshots of the interface with pretend data. No dependencies: Chrome's own protocol.
//   CHROME=/path/to/chrome node scripts/shots.mjs OUT_DIR 'name=?mock=flying@1280x800' …
// Needs `pnpm dev --port 5199` (or UI=http://host:port). Prints console errors and
// anything that overflows its box, so that a broken screen never passes unseen.
import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [out, ...shots] = process.argv.slice(2)
const base = process.env.UI ?? 'http://localhost:5199/'
if (!out || !shots.length || !process.env.CHROME) {
  console.error('usage: CHROME=… node scripts/shots.mjs OUT_DIR name=?query@WxH[@scale] …')
  process.exit(2)
}
mkdirSync(out, { recursive: true })
const profile = mkdtempSync(join(tmpdir(), 'cometa-shots-'))
const chrome = spawn(process.env.CHROME, [
  '--headless=new',
  '--remote-debugging-port=0',
  '--no-first-run',
  '--hide-scrollbars',
  `--user-data-dir=${profile}`,
  'about:blank',
])
const address = await new Promise((resolve, reject) => {
  let text = ''
  chrome.stderr.on('data', (chunk) => {
    text += chunk
    const found = /DevTools listening on (ws:\S+)/.exec(text)
    if (found) resolve(found[1])
  })
  chrome.on('exit', () => reject(new Error(text)))
})
const socket = new WebSocket(address)
await new Promise((resolve) => socket.addEventListener('open', resolve))
let id = 0
const waiting = new Map()
const listeners = new Set()
socket.addEventListener('message', ({ data }) => {
  const message = JSON.parse(data)
  if (message.id) {
    const { resolve, reject } = waiting.get(message.id)
    waiting.delete(message.id)
    message.error ? reject(new Error(message.error.message)) : resolve(message.result)
  } else for (const listener of listeners) listener(message)
})
const send = (method, params = {}, sessionId) =>
  new Promise((resolve, reject) => {
    const mine = ++id
    waiting.set(mine, { resolve, reject })
    socket.send(JSON.stringify({ id: mine, method, params, sessionId }))
    // A page that Vite reloads half way never answers.
    setTimeout(() => reject(new Error(`${method}: no answer`)), 20_000).unref()
  })

/** Text cut without an ellipsis, or controls outside the window. */
const PROBE = `(() => {
  const bad = []
  for (const el of document.querySelectorAll('button, p, h1, h2, h3, label, dt, dd, span, legend')) {
    const style = getComputedStyle(el)
    const box = el.getBoundingClientRect()
    if (box.width < 2 || style.visibility === 'hidden' || el.closest('.sr-only, [aria-hidden=true], .num')) continue
    if (el.scrollWidth > el.clientWidth + 1 && style.overflowX !== 'visible' && style.textOverflow !== 'ellipsis' && style.display !== 'inline')
      bad.push('cut: ' + el.textContent.trim().slice(0, 50))
    const scrolls = el.closest('.overflow-y-auto, .overflow-x-auto, .overflow-auto')
    if (!scrolls && (box.right > innerWidth + 1 || box.bottom > innerHeight + 1 || box.left < -1 || box.top < -1))
      bad.push('outside: ' + el.textContent.trim().slice(0, 50))
  }
  if (document.documentElement.scrollWidth > innerWidth) bad.push('page scrolls sideways')
  return [...new Set(bad)]
})()`

let failed = false
async function take(shot) {
  const [, name, query, width, height, scale] = /^([^=]+)=(.*)@(\d+)x(\d+)(?:@([\d.]+))?$/.exec(shot) ?? []
  if (!name) throw new Error(`cannot read ${shot}`)
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
  const problems = []
  const listener = (message) => {
    if (message.sessionId !== sessionId) return
    if (message.method === 'Runtime.exceptionThrown')
      problems.push(
        `error: ${message.params.exceptionDetails.exception?.description ?? message.params.exceptionDetails.text}`,
      )
    if (message.method === 'Log.entryAdded' && message.params.entry.level === 'error')
      problems.push(`error: ${message.params.entry.text} ${message.params.entry.url ?? ''}`)
  }
  listeners.add(listener)
  const page = (method, params) => send(method, params, sessionId)
  await page('Runtime.enable')
  await page('Log.enable')
  await page('Page.enable')
  await page('Emulation.setDeviceMetricsOverride', {
    width: Number(width),
    height: Number(height),
    deviceScaleFactor: Number(scale ?? 1),
    mobile: false,
  })
  await page('Page.navigate', { url: new URL(query, base).href })
  await page('Runtime.evaluate', {
    awaitPromise: true,
    expression: `(async () => {
      const until = performance.now() + 15000
      while (!document.querySelector('main, dialog') && performance.now() < until) await new Promise((r) => setTimeout(r, 50))
      await document.fonts.ready
      await Promise.all([...document.images].map((image) => image.decode().catch(() => {})))
      await new Promise((r) => setTimeout(r, 900))
      // A canvas is 300 pixels wide until its first picture; some screens never get one.
      const blank = () => [...document.querySelectorAll('canvas')].some((c) => c.width === 300)
      for (let i = 0; i < 40 && blank(); i++) await new Promise((r) => setTimeout(r, 50))
    })()`,
  })
  const { result } = await page('Runtime.evaluate', { expression: PROBE, returnByValue: true })
  problems.push(...(result.value ?? []))
  const { data } = await page('Page.captureScreenshot', { format: 'png' })
  const file = join(out, `${name}.png`)
  writeFileSync(file, Buffer.from(data, 'base64'))
  listeners.delete(listener)
  await send('Target.closeTarget', { targetId })
  if (problems.length) failed = true
  console.log(`${problems.length ? 'BAD' : 'ok '} ${file}${problems.map((p) => `\n      ${p}`).join('')}`)
}

try {
  // Four pages at a time: the machine may be compiling too.
  const queue = [...shots]
  await Promise.all(
    Array.from({ length: 4 }, async () => {
      while (queue.length) {
        const shot = queue.shift()
        // Vite reloads the page the first time it meets a dependency: once more, then.
        await take(shot).catch(() => take(shot))
      }
    }),
  )
} finally {
  chrome.kill()
  await new Promise((resolve) => chrome.once('exit', resolve))
  rmSync(profile, { recursive: true, force: true, maxRetries: 5 })
}
process.exit(failed ? 1 : 0)
