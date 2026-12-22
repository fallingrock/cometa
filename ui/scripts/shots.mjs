// Screenshots of the interface with pretend data.
//   CHROME=/path/to/chrome node scripts/shots.mjs OUT_DIR 'name=?mock=flying@1280x800' …
// Needs `pnpm dev --port 5199` (or UI=http://host:port). Prints console errors and
// anything that overflows its box, so that a broken screen never passes unseen.
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { openChrome } from './chrome.mjs'

const [out, ...shots] = process.argv.slice(2)
const base = process.env.UI ?? 'http://localhost:5199/'
if (!out || !shots.length) {
  console.error('usage: CHROME=… node scripts/shots.mjs OUT_DIR name=?query@WxH[@scale] …')
  process.exit(2)
}
mkdirSync(out, { recursive: true })
const chrome = await openChrome()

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

const READY = `(async () => {
  const until = performance.now() + 15000
  while (!document.querySelector('main, dialog') && performance.now() < until) await new Promise((r) => setTimeout(r, 50))
  await document.fonts.ready
  await Promise.all([...document.images].map((image) => image.decode().catch(() => {})))
  await new Promise((r) => setTimeout(r, 900))
  // A canvas is 300 pixels wide until its first picture; some screens never get one.
  const blank = () => [...document.querySelectorAll('canvas')].some((c) => c.width === 300)
  for (let i = 0; i < 40 && blank(); i++) await new Promise((r) => setTimeout(r, 50))
})()`

let failed = false
async function take(shot) {
  const [, name, query, width, height, scale] = /^([^=]+)=(.*)@(\d+)x(\d+)(?:@([\d.]+))?$/.exec(shot) ?? []
  if (!name) throw new Error(`cannot read ${shot}`)
  const page = await chrome.page(width, height, scale)
  await page.ask('Page.navigate', { url: new URL(query, base).href })
  await page.run(READY)
  const problems = [...page.problems, ...(await page.run(PROBE))]
  const file = join(out, `${name}.png`)
  writeFileSync(file, await page.picture())
  await page.close()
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
  await chrome.close()
}
process.exit(failed ? 1 : 0)
