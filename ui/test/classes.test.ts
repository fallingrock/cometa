import { __unstable__loadDesignSystem } from 'tailwindcss'
import tailwind from 'tailwindcss/index.css?raw'
import { expect, it } from 'vitest'
import css from '../src/app.css?raw'

const files = import.meta.glob<string>(['../src/**/*.{ts,tsx}', '!../src/mock/**'], {
  query: '?raw',
  import: 'default',
  eager: true,
})

// The style sheet drops the defaults of Tailwind: a usual class that it does
// not define does nothing, and nothing says so.
it('every class exists', async () => {
  const design = await __unstable__loadDesignSystem(css, {
    loadStylesheet: async (path, base) => ({ path, base, content: tailwind }),
  })
  const own = new Set([...css.matchAll(/\.([a-z][\w-]*)/g)].map((found) => found[1]))
  const exists = (words: string[]) =>
    design.candidatesToCss(words).map((rule, i) => !!rule || words[i] === 'group' || own.has(words[i]))
  const wrong = Object.entries(files).flatMap(([file, text]) =>
    [...text.matchAll(/(class=)?(["'`])((?:(?!\2)[^\n\\$])*)\2/g)].flatMap(([, attribute, , list = '']) => {
      const words = list.split(/\s+/).filter(Boolean)
      const known = exists(words)
      // Elsewhere, a string is a list of classes if most of its words are.
      if (!attribute && known.filter(Boolean).length * 2 < words.length) return []
      return words.filter((_, i) => !known[i]).map((word) => `${word} in ${file}`)
    }),
  )
  expect([...new Set(wrong)]).toEqual([])
})
