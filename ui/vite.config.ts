import { createReadStream, existsSync, readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig, type Plugin } from 'vite'

const CRATE = resolve(import.meta.dirname, '../crates')
/** A running Cometa to develop against: COMETA_UI=127.0.0.1:PORT pnpm dev */
const APP = process.env.COMETA_UI

/** Fonts and pictures already embedded in the binary; the app serves them, so the bundle never copies them. */
const SHARED: Record<string, string> = {
  '/fonts/': `${CRATE}/cometa/assets/fonts/`,
  '/img/': `${CRATE}/cometa/assets/grafito/`,
  '/world/': `${CRATE}/core/assets/`,
}

/** The language files of the app, as the core serves them: Spanish text to translation. */
function catalog(lang: string): Record<string, string> {
  const folder = `${CRATE}/cometa/assets/i18n/`
  const out: Record<string, string> = {}
  for (const file of readdirSync(folder)) {
    const [head = '', ...lines] = readFileSync(folder + file, 'utf8')
      .trimEnd()
      .split('\n')
    const column = head.split('\t').indexOf(lang)
    for (const line of lines) {
      const cells = line.split('\t')
      if (cells[0] && cells[column]) out[cells[0]] = cells[column]
    }
  }
  return out
}

function sharedAssets(): Plugin {
  return {
    name: 'cometa-shared-assets',
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = (req.url ?? '').split('?')[0]
        const lang = /^\/i18n\/(\w+)\.json$/.exec(path)?.[1]
        if (lang && !APP) return void res.end(JSON.stringify(catalog(lang)))
        const base = Object.keys(SHARED).find((prefix) => path.startsWith(prefix))
        const file = base && resolve(SHARED[base], path.slice(base.length))
        if (!file || !existsSync(file)) return next()
        createReadStream(file).pipe(res)
      })
    },
  }
}

export default defineConfig({
  plugins: [tailwindcss(), sharedAssets()],
  oxc: { jsx: { runtime: 'automatic', importSource: 'preact' } },
  build: {
    outDir: `${CRATE}/cometa/assets/ui`,
    emptyOutDir: true,
    target: ['chrome120', 'safari17'],
    // Fixed names: the bundle is committed so that `cargo build` needs no Node.
    rollupOptions: {
      output: {
        entryFileNames: 'app.js',
        chunkFileNames: '[name].js',
        assetFileNames: '[name][extname]',
      },
    },
  },
  server: APP
    ? {
        proxy: {
          '^/(ws|tiles|media|i18n|thumb)': {
            target: `http://${APP}`,
            ws: true,
          },
        },
      }
    : {},
})
