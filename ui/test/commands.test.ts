import { expect, it } from 'vitest'

const pages: Record<string, string> = import.meta.glob(['../src/**/*.{ts,tsx}', '!../src/mock/**'], {
  query: '?raw',
  import: 'default',
  eager: true,
})
const core = Object.values(
  import.meta.glob<string>('../../crates/cometa/src/{app,basemap}{,/**/*}.rs', {
    query: '?raw',
    import: 'default',
    eager: true,
  }),
).join('\n')

/** A misspelled order would only be found by pressing its button. */
it('asks the core only for things it knows', () => {
  const orders = Object.entries(pages).flatMap(([file, source]) =>
    [...source.matchAll(/(?<![\w.])(?:ask|call)(?:<[^(]*>)?\(\s*'([\w.]+)'/g)].map(
      ([, order = '']) => [file.slice(7), order] as const,
    ),
  )
  expect(orders.length).toBeGreaterThan(20)
  const unknown = orders.filter(([, order]) => !new RegExp(`"${order}"\\s*(=>|\\||if)`).test(core))
  expect(unknown).toEqual([])
})
