import type { Find } from './types'

/** Lowercase and without accents, the rule `menu::fold` had in the old interface. */
export const fold = (text: string) =>
  text
    .toLowerCase()
    .replace(/ß/g, 'ss')
    .replace(/æ/g, 'ae')
    .replace(/œ/g, 'oe')
    .replace(/ł/g, 'l')
    .replace(/ı/g, 'i')
    .normalize('NFD')
    .replace(/\p{M}/gu, '')

/** Every word, in any order, somewhere in the entry as it reads or as it was written. */
export function search<E extends Find>(entries: E[], query: string, read: (text: string) => string): E[] {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return []
  return entries.filter((entry) => {
    const texts = [entry.title, entry.words ?? '']
    const all = fold([...texts, ...texts.map(read)].join(' '))
    return words.every((word) => all.includes(word))
  })
}
