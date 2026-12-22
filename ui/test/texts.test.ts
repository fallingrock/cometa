import { expect, it } from 'vitest'

const code: Record<string, string> = import.meta.glob(['../src/**/*.{ts,tsx}', '!../src/mock/**'], {
  query: '?raw',
  import: 'default',
  eager: true,
})
const catalogs: Record<string, string> = import.meta.glob('../../crates/cometa/assets/i18n/*.tsv', {
  query: '?raw',
  import: 'default',
  eager: true,
})

const known = new Set(
  Object.values(catalogs).flatMap((file) => file.split('\n').map((row) => row.split('\t')[0])),
)

/** Texts written in the code: `t('…')` and `msg('…')`. */
function texts(source: string): string[] {
  return [...source.matchAll(/(?<![\w.])(?:t|msg)\(\s*'((?:[^'\\]|\\.)*)'/g)].map(([, text = '']) =>
    text.replace(/\\'/g, "'"),
  )
}

it('has every text of the pages in the seven languages', () => {
  expect([known.size > 1000, Object.keys(code).length > 20]).toEqual([true, true])
  const missing = Object.entries(code).flatMap(([file, source]) =>
    texts(source)
      .filter((text) => !known.has(text))
      .map((text) => `${file.slice(7)}: ${text}`),
  )
  expect(missing).toEqual([])
})

/** A template literal or a double-quoted text would pass unseen. */
it('writes every text in single quotes, where the check above finds it', () => {
  const odd = Object.entries(code).flatMap(([file, source]) =>
    [...source.matchAll(/(?<![\w.])(?:t|msg)\(\s*[`"].*/g)].map(([line]) => `${file.slice(7)}: ${line}`),
  )
  expect(odd).toEqual([])
})
