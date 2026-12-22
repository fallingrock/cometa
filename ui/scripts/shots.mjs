// Screenshots of the interface with pretend data.
//   CHROME=/path/to/chrome node scripts/shots.mjs OUT_DIR 'name=?mock=flying@1280x800' …
// Needs `pnpm dev --port 5199` (or UI=http://host:port). Prints console errors and
// anything that overflows its box, so that a broken screen never passes unseen.
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { openChrome, PROBE, READY } from './chrome.mjs'

const [out, ...shots] = process.argv.slice(2)
const base = process.env.UI ?? 'http://localhost:5199/'
if (!out || !shots.length) {
  console.error('usage: CHROME=… node scripts/shots.mjs OUT_DIR name=?query@WxH[@scale] …')
  process.exit(2)
}
mkdirSync(out, { recursive: true })
const chrome = await openChrome()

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
