// A Chrome without a window, driven through its own protocol. No dependencies.
// CHROME is the path of the program.
import { spawn } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

/** `page()` opens a tab; `close()` leaves nothing behind. */
export async function openChrome() {
  if (!process.env.CHROME) throw new Error('CHROME=/path/to/chrome is missing')
  const profile = mkdtempSync(join(tmpdir(), 'cometa-chrome-'))
  const chrome = spawn(process.env.CHROME, [
    '--headless=new',
    '--remote-debugging-port=0',
    '--no-first-run',
    '--hide-scrollbars',
    '--autoplay-policy=no-user-gesture-required',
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
  const tabs = new Map()
  socket.addEventListener('message', ({ data }) => {
    const message = JSON.parse(data)
    if (message.id) {
      const { resolve, reject } = waiting.get(message.id)
      waiting.delete(message.id)
      message.error ? reject(new Error(message.error.message)) : resolve(message.result)
    } else tabs.get(message.sessionId)?.(message)
  })
  const send = (method, params = {}, sessionId) =>
    new Promise((resolve, reject) => {
      const mine = ++id
      waiting.set(mine, { resolve, reject })
      socket.send(JSON.stringify({ id: mine, method, params, sessionId }))
      // A page that Vite reloads half way never answers.
      setTimeout(() => reject(new Error(`${method}: no answer`)), 20_000).unref()
    })

  return {
    /** A tab of that size. `problems` fills with everything the page complains about. */
    async page(width, height, scale = 1) {
      const { targetId } = await send('Target.createTarget', { url: 'about:blank' })
      const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
      const problems = []
      tabs.set(sessionId, ({ method, params }) => {
        if (method === 'Runtime.exceptionThrown') {
          const { exception, text } = params.exceptionDetails
          problems.push(`error: ${exception?.description ?? text}`)
        }
        if (method === 'Log.entryAdded' && params.entry.level === 'error')
          problems.push(`error: ${params.entry.text} ${params.entry.url ?? ''}`)
        if (method === 'Runtime.consoleAPICalled' && ['warning', 'error'].includes(params.type))
          problems.push(`${params.type}: ${params.args.map((a) => a.value ?? a.description).join(' ')}`)
      })
      const ask = (method, params) => send(method, params, sessionId)
      for (const domain of ['Runtime', 'Log', 'Page']) await ask(`${domain}.enable`)
      await ask('Emulation.setFocusEmulationEnabled', { enabled: true })
      await ask('Emulation.setDeviceMetricsOverride', {
        width: Number(width),
        height: Number(height),
        deviceScaleFactor: Number(scale),
        mobile: false,
      })
      return {
        ask,
        problems,
        async run(expression) {
          const { result, exceptionDetails } = await ask('Runtime.evaluate', {
            expression,
            awaitPromise: true,
            returnByValue: true,
            userGesture: true,
          })
          if (exceptionDetails)
            throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
          return result.value
        },
        async picture() {
          const { data } = await ask('Page.captureScreenshot', { format: 'png' })
          return Buffer.from(data, 'base64')
        },
        async close() {
          tabs.delete(sessionId)
          await send('Target.closeTarget', { targetId })
        },
      }
    },
    async close() {
      chrome.kill()
      await new Promise((resolve) => chrome.once('exit', resolve))
      rmSync(profile, { recursive: true, force: true, maxRetries: 5 })
    },
  }
}
